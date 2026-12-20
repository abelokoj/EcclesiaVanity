//! Error types for dynamic OpenCL loading, kernel compilation, and GPU vanity execution.

use ecclesia_vanity_core::CoreError;
use thiserror::Error;

/// Errors returned by OpenCL initialization, compilation, or GPU search routines.
#[derive(Debug, Error)]
pub enum GpuError {
    /// OpenCL runtime library could not be loaded on this system.
    #[error("OpenCL runtime unavailable: {0}")]
    OpenClUnavailable(String),

    /// No OpenCL GPU devices were detected on any platform.
    #[error("no OpenCL GPU devices detected")]
    NoDevicesAvailable,

    /// Requested GPU device index is out of bounds.
    #[error("requested GPU device index {requested} not found (detected {available} GPU(s))")]
    DeviceNotFound {
        /// Requested zero-based device index.
        requested: usize,
        /// Number of available OpenCL GPUs.
        available: usize,
    },

    /// An OpenCL API call returned a non-zero error code.
    #[error("OpenCL `{fn_name}` failed with error code {code}")]
    OpenClCall {
        /// OpenCL C function name.
        fn_name: &'static str,
        /// OpenCL status code (`cl_int`).
        code: i32,
    },

    /// OpenCL program JIT compilation failed for a device.
    #[error("OpenCL kernel build failed on `{device}`:\n{log}")]
    KernelBuildFailed {
        /// Target GPU name.
        device: String,
        /// Driver compiler build log.
        log: String,
    },

    /// Passphrase salt exceeded the kernel's static buffer limit.
    #[error("passphrase salt length {len} bytes exceeds GPU limit of {max} bytes")]
    SaltTooLong {
        /// Actual NFKD salt byte length (`"mnemonic" + passphrase`).
        len: usize,
        /// Maximum supported byte length in the OpenCL kernel.
        max: usize,
    },

    /// HD derivation path exceeded the kernel's maximum depth.
    #[error("HD derivation path depth {len} exceeds GPU limit of {max} levels")]
    PathTooLong {
        /// Actual derivation path depth.
        len: usize,
        /// Maximum supported depth in the OpenCL kernel.
        max: usize,
    },

    /// Core cryptographic or RNG error.
    #[error(transparent)]
    Core(#[from] CoreError),
}
