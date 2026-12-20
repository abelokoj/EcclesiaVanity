//! Zero-SDK dynamic OpenCL GPU vanity acceleration engine for Ecclesia Vanity.

pub mod error;
mod opencl;
pub mod runner;

pub use error::GpuError;
pub use opencl::{GpuDeviceInfo, list_devices};
pub use runner::{DeviceSelection, GpuSearchConfig, resolve_device_indices, run_gpu_search};
