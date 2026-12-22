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
    /// Generate and Ed25519-sign `latest.json` + `latest.json.sig` for `nsh-updater` releases.
    ReleaseManifest(Box<ReleaseManifestArgs>),
    /// Show CLI usage help.
    Help,
}

/// CLI arguments for `cargo run -p xtask --features manifest -- release-manifest ...`.
#[cfg_attr(not(feature = "manifest"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReleaseManifestArgs {
    version: String,
    base_url: String,
    out_dir: PathBuf,
    notes_file: Option<PathBuf>,
    secret_env: String,
    key_file: Option<PathBuf>,
    verify_pubkey: Option<String>,
    links: Vec<(String, String)>,
    archives: Vec<PathBuf>,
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
  release-manifest      Build & Ed25519-sign `latest.json` + `latest.json.sig` (needs `--features manifest`)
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
        "release-manifest" => {
            parse_release_manifest(rest).map(|a| Task::ReleaseManifest(Box::new(a)))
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

fn parse_release_manifest(args: &[String]) -> Result<ReleaseManifestArgs, TaskError> {
    let mut version = None;
    let mut base_url = None;
    let mut out_dir = PathBuf::from(".");
    let mut notes_file = None;
    let mut secret_env = "ECCLESIA_UPDATER_SECRET_KEY".to_owned();
    let mut key_file = None;
    let mut verify_pubkey = None;
    let mut links = Vec::new();
    let mut archives = Vec::new();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let next_val = |idx: &mut usize, flag: &str| -> Result<String, TaskError> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| TaskError::Usage(format!("missing value for `{flag}`")))
        };
        match arg {
            "--version" => version = Some(next_val(&mut i, "--version")?),
            "--base-url" => base_url = Some(next_val(&mut i, "--base-url")?),
            "--out-dir" => out_dir = PathBuf::from(next_val(&mut i, "--out-dir")?),
            "--notes-file" => notes_file = Some(PathBuf::from(next_val(&mut i, "--notes-file")?)),
            "--secret-env" => secret_env = next_val(&mut i, "--secret-env")?,
            "--key-file" => key_file = Some(PathBuf::from(next_val(&mut i, "--key-file")?)),
            "--verify-pubkey" => verify_pubkey = Some(next_val(&mut i, "--verify-pubkey")?),
            "--link" => {
                let raw = next_val(&mut i, "--link")?;
                let Some((plat, url)) = raw.split_once('=') else {
                    return Err(TaskError::Usage(format!(
                        "invalid `--link` value `{raw}`: expected `<platform>=<https://url>`"
                    )));
                };
                links.push((plat.trim().to_owned(), url.trim().to_owned()));
            }
            flag if flag.starts_with('-') => {
                return Err(TaskError::Usage(format!(
                    "unknown flag `{flag}` for `release-manifest`"
                )));
            }
            path => archives.push(PathBuf::from(path)),
        }
        i += 1;
    }

    let version = version
        .map(|s| s.trim().trim_start_matches('v').to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            TaskError::Usage("`release-manifest` requires `--version <semver>`".into())
        })?;
    let base_url = base_url
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            TaskError::Usage("`release-manifest` requires `--base-url <https://...>`".into())
        })?;
    if archives.is_empty() {
        return Err(TaskError::Usage(
            "`release-manifest` requires at least one release archive path".into(),
        ));
    }

    Ok(ReleaseManifestArgs {
        version,
        base_url,
        out_dir,
        notes_file,
        secret_env,
        key_file,
        verify_pubkey,
        links,
        archives,
    })
}

/// Maps a release archive filename to `nsh-updater`'s `<os>-<arch>` platform key.
#[cfg(any(feature = "manifest", test))]
fn infer_platform_key(filename: &str) -> Option<&'static str> {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        if lower.contains("win-x64") || lower.contains("windows-x86_64") {
            return Some("windows-x86_64");
        }
        if lower.contains("win-arm64") || lower.contains("windows-aarch64") {
            return Some("windows-aarch64");
        }
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        if lower.contains("macos-arm64") || lower.contains("macos-aarch64") {
            return Some("macos-aarch64");
        }
        if lower.contains("macos-x64") || lower.contains("macos-x86_64") {
            return Some("macos-x86_64");
        }
        if lower.contains("linux-x64") || lower.contains("linux-x86_64") {
            return Some("linux-x86_64");
        }
        if lower.contains("linux-arm64") || lower.contains("linux-aarch64") {
            return Some("linux-aarch64");
        }
    }
    None
}

#[cfg(feature = "manifest")]
fn run_release_manifest(args: &ReleaseManifestArgs) -> Result<(), TaskError> {
    let secret = if let Some(path) = &args.key_file {
        fs::read_to_string(path).map_err(|e| {
            TaskError::Usage(format!(
                "failed reading signing key file {}: {e}",
                path.display()
            ))
        })?
    } else {
        env::var(&args.secret_env).map_err(|_| {
            TaskError::Usage(format!(
                "signing secret not set in env var `{}` (pass `--key-file` or set the env var)",
                args.secret_env
            ))
        })?
    };
    let secret = secret.trim();
    if secret.is_empty() {
        return Err(TaskError::Usage("signing secret key is empty".into()));
    }

    let mut manifest = nsh_updater::Manifest::default();
    manifest.id = "com.ecclesiavanity.app".to_owned();
    manifest.version = args.version.clone();
    if let Some(notes_path) = &args.notes_file {
        let raw = fs::read_to_string(notes_path).map_err(|e| {
            TaskError::Usage(format!(
                "failed reading notes file {}: {e}",
                notes_path.display()
            ))
        })?;
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            manifest.notes = Some(trimmed.to_owned());
        }
    }

    for archive_path in &args.archives {
        let filename = archive_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| {
                TaskError::Usage(format!(
                    "invalid archive filename: {}",
                    archive_path.display()
                ))
            })?;
        let Some(plat) = infer_platform_key(filename) else {
            return Err(TaskError::Usage(format!(
                "cannot infer nsh-updater platform key from archive `{filename}`"
            )));
        };
        let bytes = fs::read(archive_path).map_err(|e| {
            TaskError::Usage(format!(
                "failed reading archive {}: {e}",
                archive_path.display()
            ))
        })?;
        let mut asset = nsh_updater::Asset::default();
        asset.url = format!("{}/{filename}", args.base_url);
        asset.sha256 = Some(nsh_updater::sha256(&bytes));
        asset.size = Some(bytes.len() as u64);
        manifest.platforms.insert(plat.to_owned(), asset);
    }

    for (plat, url) in &args.links {
        let mut asset = nsh_updater::Asset::default();
        asset.url = url.clone();
        manifest.platforms.insert(plat.clone(), asset);
    }

    let mut manifest_json = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| TaskError::Usage(format!("failed serializing latest.json: {e}")))?;
    manifest_json.push(b'\n');

    let sig = nsh_updater::sign(secret, &manifest_json)
        .map_err(|e| TaskError::Usage(format!("failed signing latest.json: {e}")))?;

    if let Some(pubkey) = &args.verify_pubkey {
        let trimmed_pub = pubkey.trim();
        if !trimmed_pub.is_empty() {
            nsh_updater::verify(trimmed_pub, &manifest_json, sig.as_bytes()).map_err(|e| {
                TaskError::Usage(format!(
                    "signature verification failed against expected public key: {e}"
                ))
            })?;
        }
    }

    fs::create_dir_all(&args.out_dir).map_err(|e| {
        TaskError::Usage(format!(
            "failed creating output directory {}: {e}",
            args.out_dir.display()
        ))
    })?;
    let manifest_out = args.out_dir.join(nsh_updater::MANIFEST);
    let sig_out = args.out_dir.join(nsh_updater::SIGNATURE);
    fs::write(&manifest_out, &manifest_json)
        .map_err(|e| TaskError::Usage(format!("failed writing {}: {e}", manifest_out.display())))?;
    fs::write(&sig_out, format!("{sig}\n"))
        .map_err(|e| TaskError::Usage(format!("failed writing {}: {e}", sig_out.display())))?;

    println!(
        "Signed release manifest v{} ({} platform entries) -> {}, {}",
        args.version,
        manifest.platforms.len(),
        manifest_out.display(),
        sig_out.display()
    );
    Ok(())
}

#[cfg(not(feature = "manifest"))]
fn run_release_manifest(_args: &ReleaseManifestArgs) -> Result<(), TaskError> {
    Err(TaskError::Usage(
        "`release-manifest` requires the `manifest` feature: run `cargo run -p xtask --features manifest -- release-manifest ...`".into(),
    ))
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
        Task::ReleaseManifest(ref args) => run_release_manifest(args),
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

    #[test]
    fn infers_platform_keys_for_release_archives() {
        assert_eq!(
            infer_platform_key("EcclesiaVanity-v0.1.0-beta.2-2026-12-21-win-x64-portable.zip"),
            Some("windows-x86_64")
        );
        assert_eq!(
            infer_platform_key("EcclesiaVanity-v0.1.0-beta.2-2026-12-21-macos-arm64.tar.gz"),
            Some("macos-aarch64")
        );
        assert_eq!(
            infer_platform_key("EcclesiaVanity-v0.1.0-beta.2-2026-12-21-macos-x64.tar.gz"),
            Some("macos-x86_64")
        );
        assert_eq!(
            infer_platform_key("EcclesiaVanity-v0.1.0-beta.2-2026-12-21-linux-x64.tar.gz"),
            Some("linux-x86_64")
        );
        assert_eq!(
            infer_platform_key("EcclesiaVanity-v0.1.0-beta.2-2026-12-21-win-x64.exe"),
            None
        );
    }

    #[cfg(feature = "manifest")]
    #[test]
    fn signs_and_verifies_release_manifest_roundtrip() {
        let base = env::temp_dir().join(format!(
            "ecclesia-xtask-manifest-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("create temp dir");

        let archive = base.join("EcclesiaVanity-v0.2.0-2026-12-21-win-x64-portable.zip");
        fs::write(&archive, b"sample-portable-zip-bytes").expect("write archive");
        let key_file = base.join("test.secret");
        fs::write(&key_file, "vQzUNomgvnSYh730LmUSpK9FgSeTZKmm6gioJaZxgR8=").expect("write key");
        let out_dir = base.join("out");

        let args = ReleaseManifestArgs {
            version: "0.2.0".to_owned(),
            base_url: "https://github.com/EccleSoftLabs/EcclesiaVanity/releases/download/v0.2.0"
                .to_owned(),
            out_dir: out_dir.clone(),
            notes_file: None,
            secret_env: "UNUSED".to_owned(),
            key_file: Some(key_file),
            verify_pubkey: Some("FxuwDvP7LJLRzgD53xyTmyu5Gw2Fdu+BIGNq8hYMdSg=".to_owned()),
            links: vec![(
                "ios".to_owned(),
                "https://github.com/EccleSoftLabs/EcclesiaVanity/releases/tag/v0.2.0".to_owned(),
            )],
            archives: vec![archive],
        };
        run_release_manifest(&args).expect("manifest generation and signature verification");

        let manifest_bytes = fs::read(out_dir.join("latest.json")).expect("read latest.json");
        let sig_bytes = fs::read(out_dir.join("latest.json.sig")).expect("read latest.json.sig");

        let mut cfg = nsh_updater::Config::default();
        cfg.id = "com.ecclesiavanity.app".to_owned();
        cfg.version = "0.1.0-beta.1".to_owned();
        cfg.github = Some("EccleSoftLabs/EcclesiaVanity".to_owned());
        cfg.public_key = Some("FxuwDvP7LJLRzgD53xyTmyu5Gw2Fdu+BIGNq8hYMdSg=".to_owned());

        let found = cfg
            .check(&manifest_bytes, Some(&sig_bytes), "windows-x86_64")
            .expect("config check")
            .expect("0.2.0 offered");
        assert_eq!(found.version, "0.2.0");
        assert_eq!(
            found.url,
            "https://github.com/EccleSoftLabs/EcclesiaVanity/releases/download/v0.2.0/EcclesiaVanity-v0.2.0-2026-12-21-win-x64-portable.zip"
        );
        let _ = fs::remove_dir_all(&base);
    }
}
