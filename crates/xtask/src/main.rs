//! Zero-dependency workspace automation CLI (`cargo xtask <command>`).

use std::{
    env,
    error::Error,
    ffi::OsStr,
    fmt, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

/// Network access mode for `cargo` invocations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NetworkMode {
    /// Pass `--offline` so verification never reaches out unexpectedly.
    Offline,
    /// Allow `cargo` to access crates.io when explicitly requested.
    Online,
}

/// Parsed `xtask` command.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Task {
    /// Run `cargo fmt --check`, `cargo clippy -D warnings`, and `cargo test --workspace`.
    Verify { network: NetworkMode },
    /// Run hygiene audit over tracked repository files (em dashes, personal paths, gitignore hygiene).
    Audit,
    /// Build optimized release binaries for CLI and desktop app.
    BuildRelease,
    /// Build versioned Windows installer via Inno Setup 6 (`platforms/windows/build-installer.ps1`).
    BuildInstaller,
    /// Validate the Native Shell app manifest and crate via `nsh check app`.
    NshCheck,
    /// Launch the Native Shell desktop app in the installed `nsh` host (`nsh run app`).
    NshRun,
    /// Show CLI usage help.
    Help,
}

/// Error returned when parsing arguments or running a workspace task fails.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TaskError {
    Usage(String),
    WorkspaceRootNotFound,
    SpawnFailed { program: String, detail: String },
    CommandFailed { program: String, status: String },
    AuditFailed(Vec<String>),
}

impl fmt::Display for TaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(msg) => write!(f, "invalid arguments: {msg}\n\n{USAGE}"),
            Self::WorkspaceRootNotFound => {
                write!(f, "unable to locate workspace root containing Cargo.toml")
            }
            Self::SpawnFailed { program, detail } => {
                write!(f, "failed to launch `{program}`: {detail}")
            }
            Self::CommandFailed { program, status } => {
                write!(f, "`{program}` exited unsuccessfully ({status})")
            }
            Self::AuditFailed(findings) => {
                writeln!(
                    f,
                    "repository hygiene audit found {} issue(s):",
                    findings.len()
                )?;
                for item in findings {
                    writeln!(f, "  - {item}")?;
                }
                Ok(())
            }
        }
    }
}

impl Error for TaskError {}

const USAGE: &str = "\
Usage: cargo xtask <command> [options]

Commands:
  verify [--online]     Run rustfmt check, clippy (-D warnings), and full workspace tests
  audit                 Scan tracked files for em dashes, hardcoded personal paths, and leaks
  build-release         Compile optimized release binaries (CLI and NSH desktop app)
  build-installer       Build a versioned Windows installer in `dist/` (requires Inno Setup 6)
  nsh-check             Validate `app/nsh.json` and Rust UI crate using the installed `nsh` CLI
  nsh-run               Launch `app/` in the installed Native Shell (`nsh`) desktop host
  help                  Show this help message";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_args(&args).and_then(run_task) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args(args: &[String]) -> Result<Task, TaskError> {
    let Some((cmd, rest)) = args.split_first() else {
        return Ok(Task::Help);
    };

    match cmd.as_str() {
        "help" | "-h" | "--help" => Ok(Task::Help),
        "verify" => parse_verify(rest),
        "audit" => {
            if rest.is_empty() {
                Ok(Task::Audit)
            } else {
                Err(TaskError::Usage(format!(
                    "unexpected arguments for `audit`: {}",
                    rest.join(" ")
                )))
            }
        }
        "build-release" => {
            if rest.is_empty() {
                Ok(Task::BuildRelease)
            } else {
                Err(TaskError::Usage(format!(
                    "unexpected arguments for `build-release`: {}",
                    rest.join(" ")
                )))
            }
        }
        "build-installer" => {
            if rest.is_empty() {
                Ok(Task::BuildInstaller)
            } else {
                Err(TaskError::Usage(format!(
                    "unexpected arguments for `build-installer`: {}",
                    rest.join(" ")
                )))
            }
        }
        "nsh-check" => {
            if rest.is_empty() {
                Ok(Task::NshCheck)
            } else {
                Err(TaskError::Usage(format!(
                    "unexpected arguments for `nsh-check`: {}",
                    rest.join(" ")
                )))
            }
        }
        "nsh-run" => {
            if rest.is_empty() {
                Ok(Task::NshRun)
            } else {
                Err(TaskError::Usage(format!(
                    "unexpected arguments for `nsh-run`: {}",
                    rest.join(" ")
                )))
            }
        }
        other => Err(TaskError::Usage(format!("unknown command `{other}`"))),
    }
}

fn parse_verify(args: &[String]) -> Result<Task, TaskError> {
    let mut network = NetworkMode::Offline;
    for arg in args {
        match arg.as_str() {
            "--online" => network = NetworkMode::Online,
            "--offline" => network = NetworkMode::Offline,
            other => {
                return Err(TaskError::Usage(format!(
                    "unexpected flag `{other}` for `verify`"
                )));
            }
        }
    }
    Ok(Task::Verify { network })
}

fn run_task(task: Task) -> Result<(), TaskError> {
    match task {
        Task::Help => {
            println!("{USAGE}");
            Ok(())
        }
        Task::Verify { network } => {
            let root = workspace_root()?;
            let cargo = cargo_bin();

            run_checked(&cargo, &["fmt", "--all", "--", "--check"], &root)?;

            let mut clippy_args = vec!["clippy", "--workspace", "--all-targets"];
            if network == NetworkMode::Offline {
                clippy_args.push("--offline");
            }
            clippy_args.extend(["--", "-D", "warnings"]);
            run_checked(&cargo, &clippy_args, &root)?;

            let mut test_args = vec!["test", "--workspace"];
            if network == NetworkMode::Offline {
                test_args.push("--offline");
            }
            run_checked(&cargo, &test_args, &root)?;
            Ok(())
        }
        Task::Audit => {
            let root = workspace_root()?;
            let findings = run_hygiene_audit(&root)?;
            if findings.is_empty() {
                println!("Hygiene audit passed: zero issues found.");
                Ok(())
            } else {
                Err(TaskError::AuditFailed(findings))
            }
        }
        Task::BuildRelease => {
            let root = workspace_root()?;
            let cargo = cargo_bin();
            run_checked(
                &cargo,
                &[
                    "build",
                    "--release",
                    "-p",
                    "ecclesia-vanity-cli",
                    "-p",
                    "ecclesia-vanity-app",
                ],
                &root,
            )
        }
        Task::BuildInstaller => {
            let root = workspace_root()?;
            let script = root.join("platforms/windows/build-installer.ps1");
            run_checked(
                "powershell",
                &[
                    OsStr::new("-ExecutionPolicy"),
                    OsStr::new("Bypass"),
                    OsStr::new("-File"),
                    script.as_os_str(),
                ],
                &root,
            )
        }
        Task::NshCheck => {
            let root = workspace_root()?;
            run_checked("nsh", &["check", "app"], &root)
        }
        Task::NshRun => {
            let root = workspace_root()?;
            run_checked("nsh", &["run", "app"], &root)
        }
    }
}

fn cargo_bin() -> String {
    env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned())
}

fn workspace_root() -> Result<PathBuf, TaskError> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let Some(root) = manifest_dir.parent().and_then(Path::parent) else {
        return Err(TaskError::WorkspaceRootNotFound);
    };
    if root.join("Cargo.toml").is_file() {
        Ok(root.to_path_buf())
    } else {
        Err(TaskError::WorkspaceRootNotFound)
    }
}

fn run_checked<S: AsRef<OsStr>>(program: &str, args: &[S], cwd: &Path) -> Result<(), TaskError> {
    let status = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .status()
        .map_err(|err| TaskError::SpawnFailed {
            program: program.to_owned(),
            detail: err.to_string(),
        })?;

    if status.success() {
        Ok(())
    } else {
        Err(TaskError::CommandFailed {
            program: program.to_owned(),
            status: status.to_string(),
        })
    }
}

fn run_hygiene_audit(root: &Path) -> Result<Vec<String>, TaskError> {
    let mut findings = Vec::new();
    let files = collect_public_files(root);

    let forbidden_paths = [
        concat!("C:\\", "Users\\"),
        concat!("C:\\", "dev\\"),
        concat!("c:\\", "Users\\"),
        concat!("c:\\", "dev\\"),
    ];

    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };

        if content.contains('\u{2014}') {
            findings.push(format!("{rel}: contains Unicode em dash (U+2014)"));
        }

        for marker in forbidden_paths {
            if content.contains(marker) {
                findings.push(format!("{rel}: contains hardcoded local path `{marker}`"));
            }
        }

        if rel == ".gitignore" && content.to_lowercase().contains("dev notes") {
            findings.push(".gitignore must not reference private dev notes".to_owned());
        }
    }

    Ok(findings)
}

fn collect_public_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();

            if path.is_dir() {
                if matches!(
                    name_str.as_ref(),
                    ".git" | "target" | "dist" | ".nsh" | "dev notes"
                ) {
                    continue;
                }
                stack.push(path);
            } else if path.is_file() {
                if name_str == "Cargo.lock" {
                    continue;
                }
                out.push(path);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_verify_and_audit_commands() {
        assert_eq!(
            parse_args(&["verify".to_owned()]).expect("verify offline"),
            Task::Verify {
                network: NetworkMode::Offline
            }
        );
        assert_eq!(
            parse_args(&["verify".to_owned(), "--online".to_owned()]).expect("verify online"),
            Task::Verify {
                network: NetworkMode::Online
            }
        );
        assert_eq!(
            parse_args(&["audit".to_owned()]).expect("audit"),
            Task::Audit
        );
        assert!(parse_args(&["unknown".to_owned()]).is_err());
    }
}
