# Platform Integration Notes

Ecclesia Vanity targets Windows, macOS, and Linux from a single Rust workspace using Native Shell (`nsh`) and dynamic OpenCL runtime loading:

- **Windows**: Builds directly against the MSVC toolchain (`x86_64-pc-windows-msvc`). GPU acceleration loads `OpenCL.dll` dynamically from the system graphics driver (NVIDIA, AMD, or Intel) with no OpenCL SDK required at build time.
- **Linux**: Builds with GTK/NSH native bindings. GPU acceleration loads `libOpenCL.so.1` (falling back to `libOpenCL.so`) dynamically at runtime.
- **macOS**: Builds with AppKit/NSH native bindings. GPU acceleration loads `/System/Library/Frameworks/OpenCL.framework/OpenCL` dynamically at runtime.

Platform-specific installer manifests and bundling scripts live in subdirectories here as release packaging targets are added.
