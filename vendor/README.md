# Vendored Dependencies

Ecclesia Vanity builds directly against pinned crates.io dependencies tracked in `Cargo.lock` and verified through `cargo deny check`, with zero vendored forks currently required.

If a security fix or compatibility patch to an upstream crate becomes necessary before an official upstream release is published, place the minimal patched copy in a dedicated subdirectory here alongside a `README.md` documenting the exact upstream version, provenance Uniform Resource Locator (URL), and patch diff. Wire the local override through `[patch.crates-io]` in the workspace `Cargo.toml` until the upstream release is available.
