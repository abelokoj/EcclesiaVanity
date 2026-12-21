//! Zero-SDK dynamic OpenCL 1.2+ loader and RAII resource wrappers.
//!
//! Loads the host OpenCL ICD library dynamically at runtime (`OpenCL.dll` on Windows,
//! `libOpenCL.so.1`/`libOpenCL.so` on Linux, `OpenCL.framework/OpenCL` on macOS) with
//! no compile-time SDK dependency.

use std::{
    ffi::{CString, c_char, c_void},
    ptr,
    sync::OnceLock,
};

use libloading::Library;
use serde::{Deserialize, Serialize};

use crate::error::GpuError;

pub(crate) type ClPlatformId = *mut c_void;
pub(crate) type ClDeviceId = *mut c_void;
pub(crate) type ClContext = *mut c_void;
pub(crate) type ClCommandQueue = *mut c_void;
pub(crate) type ClProgram = *mut c_void;
pub(crate) type ClKernel = *mut c_void;
pub(crate) type ClMem = *mut c_void;
pub(crate) type ClEvent = *mut c_void;

pub(crate) const CL_SUCCESS: i32 = 0;
pub(crate) const CL_DEVICE_NOT_FOUND: i32 = -1;

pub(crate) const CL_DEVICE_TYPE_CPU: u64 = 1 << 1;
const CL_DEVICE_TYPE_GPU: u64 = 1 << 2;

const CL_PLATFORM_NAME: u32 = 0x0902;

const CL_DEVICE_MAX_COMPUTE_UNITS: u32 = 0x1002;
const CL_DEVICE_MAX_WORK_GROUP_SIZE: u32 = 0x1004;
const CL_DEVICE_MAX_CLOCK_FREQUENCY: u32 = 0x100C;
const CL_DEVICE_GLOBAL_MEM_SIZE: u32 = 0x101F;
const CL_DEVICE_NAME: u32 = 0x102B;
const CL_DEVICE_VENDOR: u32 = 0x102C;
const CL_DEVICE_VERSION: u32 = 0x102F;

const CL_PROGRAM_BUILD_LOG: u32 = 0x1183;

pub(crate) const CL_MEM_READ_WRITE: u64 = 1 << 0;
pub(crate) const CL_MEM_WRITE_ONLY: u64 = 1 << 1;
pub(crate) const CL_MEM_READ_ONLY: u64 = 1 << 2;
pub(crate) const CL_MEM_COPY_HOST_PTR: u64 = 1 << 5;

pub(crate) const CL_TRUE: u32 = 1;

type FnGetPlatformIds = unsafe extern "system" fn(u32, *mut ClPlatformId, *mut u32) -> i32;
type FnGetPlatformInfo =
    unsafe extern "system" fn(ClPlatformId, u32, usize, *mut c_void, *mut usize) -> i32;
type FnGetDeviceIds =
    unsafe extern "system" fn(ClPlatformId, u64, u32, *mut ClDeviceId, *mut u32) -> i32;
type FnGetDeviceInfo =
    unsafe extern "system" fn(ClDeviceId, u32, usize, *mut c_void, *mut usize) -> i32;
type FnCreateContext = unsafe extern "system" fn(
    *const isize,
    u32,
    *const ClDeviceId,
    *const c_void,
    *mut c_void,
    *mut i32,
) -> ClContext;
type FnReleaseContext = unsafe extern "system" fn(ClContext) -> i32;
type FnCreateCommandQueue =
    unsafe extern "system" fn(ClContext, ClDeviceId, u64, *mut i32) -> ClCommandQueue;
type FnReleaseCommandQueue = unsafe extern "system" fn(ClCommandQueue) -> i32;
type FnCreateProgramWithSource = unsafe extern "system" fn(
    ClContext,
    u32,
    *const *const c_char,
    *const usize,
    *mut i32,
) -> ClProgram;
type FnBuildProgram = unsafe extern "system" fn(
    ClProgram,
    u32,
    *const ClDeviceId,
    *const c_char,
    *const c_void,
    *mut c_void,
) -> i32;
type FnGetProgramBuildInfo =
    unsafe extern "system" fn(ClProgram, ClDeviceId, u32, usize, *mut c_void, *mut usize) -> i32;
type FnReleaseProgram = unsafe extern "system" fn(ClProgram) -> i32;
type FnCreateKernel = unsafe extern "system" fn(ClProgram, *const c_char, *mut i32) -> ClKernel;
type FnSetKernelArg = unsafe extern "system" fn(ClKernel, u32, usize, *const c_void) -> i32;
type FnReleaseKernel = unsafe extern "system" fn(ClKernel) -> i32;
type FnCreateBuffer =
    unsafe extern "system" fn(ClContext, u64, usize, *mut c_void, *mut i32) -> ClMem;
type FnReleaseMemObject = unsafe extern "system" fn(ClMem) -> i32;
type FnEnqueueWriteBuffer = unsafe extern "system" fn(
    ClCommandQueue,
    ClMem,
    u32,
    usize,
    usize,
    *const c_void,
    u32,
    *const ClEvent,
    *mut ClEvent,
) -> i32;
type FnEnqueueReadBuffer = unsafe extern "system" fn(
    ClCommandQueue,
    ClMem,
    u32,
    usize,
    usize,
    *mut c_void,
    u32,
    *const ClEvent,
    *mut ClEvent,
) -> i32;
type FnEnqueueNdRangeKernel = unsafe extern "system" fn(
    ClCommandQueue,
    ClKernel,
    u32,
    *const usize,
    *const usize,
    *const usize,
    u32,
    *const ClEvent,
    *mut ClEvent,
) -> i32;
type FnFlush = unsafe extern "system" fn(ClCommandQueue) -> i32;
type FnFinish = unsafe extern "system" fn(ClCommandQueue) -> i32;

/// Dynamically loaded OpenCL 1.2 function table kept alive for process lifetime.
pub(crate) struct OpenClLib {
    _library: Library,
    cl_get_platform_ids: FnGetPlatformIds,
    cl_get_platform_info: FnGetPlatformInfo,
    cl_get_device_ids: FnGetDeviceIds,
    cl_get_device_info: FnGetDeviceInfo,
    cl_create_context: FnCreateContext,
    cl_release_context: FnReleaseContext,
    cl_create_command_queue: FnCreateCommandQueue,
    cl_release_command_queue: FnReleaseCommandQueue,
    cl_create_program_with_source: FnCreateProgramWithSource,
    cl_build_program: FnBuildProgram,
    cl_get_program_build_info: FnGetProgramBuildInfo,
    cl_release_program: FnReleaseProgram,
    cl_create_kernel: FnCreateKernel,
    cl_set_kernel_arg: FnSetKernelArg,
    cl_release_kernel: FnReleaseKernel,
    cl_create_buffer: FnCreateBuffer,
    cl_release_mem_object: FnReleaseMemObject,
    cl_enqueue_write_buffer: FnEnqueueWriteBuffer,
    cl_enqueue_read_buffer: FnEnqueueReadBuffer,
    cl_enqueue_nd_range_kernel: FnEnqueueNdRangeKernel,
    cl_flush: FnFlush,
    cl_finish: FnFinish,
}

// SAFETY: OpenCL 1.2 ICD function pointers are immutable process-global C entry points,
// and `Library` lives inside a static `OnceLock` for the entire process lifetime.
unsafe impl Send for OpenClLib {}
// SAFETY: OpenCL API entry points are thread-safe to invoke across worker threads.
unsafe impl Sync for OpenClLib {}

static OPENCL_LIB: OnceLock<Result<OpenClLib, String>> = OnceLock::new();

#[cfg(target_os = "windows")]
const CANDIDATE_LIBS: &[&str] = &["OpenCL.dll"];

#[cfg(target_os = "macos")]
const CANDIDATE_LIBS: &[&str] = &[
    "/System/Library/Frameworks/OpenCL.framework/OpenCL",
    "OpenCL.framework/OpenCL",
];

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const CANDIDATE_LIBS: &[&str] = &["libOpenCL.so.1", "libOpenCL.so"];

impl OpenClLib {
    /// Returns a reference to the process-wide dynamically loaded OpenCL library.
    pub(crate) fn load() -> Result<&'static Self, GpuError> {
        let res = OPENCL_LIB.get_or_init(Self::try_load_uncached);
        res.as_ref()
            .map_err(|msg| GpuError::OpenClUnavailable(msg.clone()))
    }

    fn try_load_uncached() -> Result<Self, String> {
        let mut last_err = String::from("no OpenCL candidate library matched");
        let mut loaded = None;
        for candidate in CANDIDATE_LIBS {
            // SAFETY: Loading the standard OS OpenCL ICD shared library. On Windows, restrict the
            // DLL search strictly to `%SystemRoot%\System32` (`LOAD_LIBRARY_SEARCH_SYSTEM32`) so
            // a planted `OpenCL.dll` in Downloads or a per-user install directory can never hijack
            // the key-generation process.
            #[cfg(target_os = "windows")]
            let attempt = {
                const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
                unsafe {
                    libloading::os::windows::Library::load_with_flags(
                        *candidate,
                        LOAD_LIBRARY_SEARCH_SYSTEM32,
                    )
                    .map(Library::from)
                }
            };
            #[cfg(not(target_os = "windows"))]
            let attempt = unsafe { Library::new(*candidate) };

            match attempt {
                Ok(lib) => {
                    loaded = Some(lib);
                    break;
                }
                Err(err) => {
                    last_err = format!("{candidate}: {err}");
                }
            }
        }
        let lib = loaded.ok_or(last_err)?;

        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                // SAFETY: Loading standard OpenCL 1.2 C ABI symbols from the ICD library.
                // Symbols stay valid because `_library` is stored inside `Self` in a static `OnceLock`.
                let s: libloading::Symbol<'_, $ty> = unsafe { lib.get($name) }
                    .map_err(|e| format!("missing OpenCL symbol {}: {e}", String::from_utf8_lossy($name)))?;
                *s
            }};
        }

        Ok(Self {
            cl_get_platform_ids: sym!(b"clGetPlatformIDs\0", FnGetPlatformIds),
            cl_get_platform_info: sym!(b"clGetPlatformInfo\0", FnGetPlatformInfo),
            cl_get_device_ids: sym!(b"clGetDeviceIDs\0", FnGetDeviceIds),
            cl_get_device_info: sym!(b"clGetDeviceInfo\0", FnGetDeviceInfo),
            cl_create_context: sym!(b"clCreateContext\0", FnCreateContext),
            cl_release_context: sym!(b"clReleaseContext\0", FnReleaseContext),
            cl_create_command_queue: sym!(b"clCreateCommandQueue\0", FnCreateCommandQueue),
            cl_release_command_queue: sym!(b"clReleaseCommandQueue\0", FnReleaseCommandQueue),
            cl_create_program_with_source: sym!(
                b"clCreateProgramWithSource\0",
                FnCreateProgramWithSource
            ),
            cl_build_program: sym!(b"clBuildProgram\0", FnBuildProgram),
            cl_get_program_build_info: sym!(b"clGetProgramBuildInfo\0", FnGetProgramBuildInfo),
            cl_release_program: sym!(b"clReleaseProgram\0", FnReleaseProgram),
            cl_create_kernel: sym!(b"clCreateKernel\0", FnCreateKernel),
            cl_set_kernel_arg: sym!(b"clSetKernelArg\0", FnSetKernelArg),
            cl_release_kernel: sym!(b"clReleaseKernel\0", FnReleaseKernel),
            cl_create_buffer: sym!(b"clCreateBuffer\0", FnCreateBuffer),
            cl_release_mem_object: sym!(b"clReleaseMemObject\0", FnReleaseMemObject),
            cl_enqueue_write_buffer: sym!(b"clEnqueueWriteBuffer\0", FnEnqueueWriteBuffer),
            cl_enqueue_read_buffer: sym!(b"clEnqueueReadBuffer\0", FnEnqueueReadBuffer),
            cl_enqueue_nd_range_kernel: sym!(b"clEnqueueNDRangeKernel\0", FnEnqueueNdRangeKernel),
            cl_flush: sym!(b"clFlush\0", FnFlush),
            cl_finish: sym!(b"clFinish\0", FnFinish),
            _library: lib,
        })
    }

    fn platform_string(&self, platform: ClPlatformId, param: u32) -> String {
        let mut size = 0usize;
        // SAFETY: Querying platform info string byte length with a valid platform handle.
        let rc =
            unsafe { (self.cl_get_platform_info)(platform, param, 0, ptr::null_mut(), &mut size) };
        if rc != CL_SUCCESS || size == 0 {
            return String::new();
        }
        let mut buf = vec![0u8; size];
        // SAFETY: `buf` has length `size` matching the previous query.
        let rc = unsafe {
            (self.cl_get_platform_info)(
                platform,
                param,
                size,
                buf.as_mut_ptr().cast::<c_void>(),
                ptr::null_mut(),
            )
        };
        if rc != CL_SUCCESS {
            return String::new();
        }
        trim_c_string(&buf)
    }

    fn device_string(&self, device: ClDeviceId, param: u32) -> String {
        let mut size = 0usize;
        // SAFETY: Querying device info string length with a valid device handle.
        let rc = unsafe { (self.cl_get_device_info)(device, param, 0, ptr::null_mut(), &mut size) };
        if rc != CL_SUCCESS || size == 0 {
            return String::new();
        }
        let mut buf = vec![0u8; size];
        // SAFETY: `buf` has length `size` matching the previous query.
        let rc = unsafe {
            (self.cl_get_device_info)(
                device,
                param,
                size,
                buf.as_mut_ptr().cast::<c_void>(),
                ptr::null_mut(),
            )
        };
        if rc != CL_SUCCESS {
            return String::new();
        }
        trim_c_string(&buf)
    }

    fn device_u32(&self, device: ClDeviceId, param: u32) -> u32 {
        let mut val = 0u32;
        // SAFETY: Writing a `u32` scalar device property into `&mut val`.
        let rc = unsafe {
            (self.cl_get_device_info)(
                device,
                param,
                std::mem::size_of::<u32>(),
                (&raw mut val).cast::<c_void>(),
                ptr::null_mut(),
            )
        };
        if rc == CL_SUCCESS { val } else { 0 }
    }

    fn device_u64(&self, device: ClDeviceId, param: u32) -> u64 {
        let mut val = 0u64;
        // SAFETY: Writing a `u64` scalar device property into `&mut val`.
        let rc = unsafe {
            (self.cl_get_device_info)(
                device,
                param,
                std::mem::size_of::<u64>(),
                (&raw mut val).cast::<c_void>(),
                ptr::null_mut(),
            )
        };
        if rc == CL_SUCCESS { val } else { 0 }
    }

    fn device_usize(&self, device: ClDeviceId, param: u32) -> usize {
        let mut val = 0usize;
        // SAFETY: Writing a `usize` (`size_t`) device property into `&mut val`.
        let rc = unsafe {
            (self.cl_get_device_info)(
                device,
                param,
                std::mem::size_of::<usize>(),
                (&raw mut val).cast::<c_void>(),
                ptr::null_mut(),
            )
        };
        if rc == CL_SUCCESS { val } else { 0 }
    }

    pub(crate) fn enumerate_handles(&self) -> Result<Vec<(GpuDeviceInfo, ClDeviceId)>, GpuError> {
        let mut num_platforms = 0u32;
        // SAFETY: Querying available OpenCL platform count.
        let rc = unsafe { (self.cl_get_platform_ids)(0, ptr::null_mut(), &mut num_platforms) };
        if rc == CL_DEVICE_NOT_FOUND || num_platforms == 0 {
            return Ok(Vec::new());
        }
        check_cl("clGetPlatformIDs", rc)?;

        let mut platforms = vec![ptr::null_mut(); num_platforms as usize];
        // SAFETY: `platforms` has length `num_platforms`.
        let rc = unsafe {
            (self.cl_get_platform_ids)(num_platforms, platforms.as_mut_ptr(), ptr::null_mut())
        };
        check_cl("clGetPlatformIDs", rc)?;

        let allow_cpu_opencl = std::env::var("EV_ALLOW_CPU_OPENCL")
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let device_type = if allow_cpu_opencl {
            CL_DEVICE_TYPE_GPU | CL_DEVICE_TYPE_CPU
        } else {
            CL_DEVICE_TYPE_GPU
        };

        let mut result = Vec::new();
        for platform in platforms {
            let platform_name = self.platform_string(platform, CL_PLATFORM_NAME);
            let mut num_devices = 0u32;
            // SAFETY: Querying OpenCL device count on this platform (`GPU` by default, or
            // `GPU | CPU` when `EV_ALLOW_CPU_OPENCL=1` is set for headless PoCL CI verification).
            let rc = unsafe {
                (self.cl_get_device_ids)(
                    platform,
                    device_type,
                    0,
                    ptr::null_mut(),
                    &mut num_devices,
                )
            };
            if rc == CL_DEVICE_NOT_FOUND || num_devices == 0 {
                continue;
            }
            if rc != CL_SUCCESS {
                continue;
            }

            let mut dev_ids = vec![ptr::null_mut(); num_devices as usize];
            // SAFETY: `dev_ids` has length `num_devices`.
            let rc = unsafe {
                (self.cl_get_device_ids)(
                    platform,
                    device_type,
                    num_devices,
                    dev_ids.as_mut_ptr(),
                    ptr::null_mut(),
                )
            };
            if rc != CL_SUCCESS {
                continue;
            }

            for dev_id in dev_ids {
                let info = GpuDeviceInfo {
                    index: result.len(),
                    name: self.device_string(dev_id, CL_DEVICE_NAME),
                    vendor: self.device_string(dev_id, CL_DEVICE_VENDOR),
                    version: self.device_string(dev_id, CL_DEVICE_VERSION),
                    platform_name: platform_name.clone(),
                    compute_units: self.device_u32(dev_id, CL_DEVICE_MAX_COMPUTE_UNITS),
                    global_mem_bytes: self.device_u64(dev_id, CL_DEVICE_GLOBAL_MEM_SIZE),
                    max_work_group_size: self.device_usize(dev_id, CL_DEVICE_MAX_WORK_GROUP_SIZE),
                    max_clock_mhz: self.device_u32(dev_id, CL_DEVICE_MAX_CLOCK_FREQUENCY),
                };
                result.push((info, dev_id));
            }
        }
        Ok(result)
    }
}

/// Descriptive metadata for an enumerated OpenCL GPU device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuDeviceInfo {
    /// Zero-based device index across all OpenCL platforms.
    pub index: usize,
    /// Driver-reported GPU model name.
    pub name: String,
    /// GPU vendor string.
    pub vendor: String,
    /// Supported OpenCL C / runtime version string.
    pub version: String,
    /// Parent OpenCL platform name.
    pub platform_name: String,
    /// Number of hardware compute units (SMs on NVIDIA, CUs on AMD).
    pub compute_units: u32,
    /// Total global device memory in bytes.
    pub global_mem_bytes: u64,
    /// Maximum OpenCL work-group size.
    pub max_work_group_size: usize,
    /// Maximum reported GPU clock frequency in MHz.
    pub max_clock_mhz: u32,
}

impl GpuDeviceInfo {
    /// Returns device global memory in MiB.
    #[must_use]
    pub const fn global_mem_mib(&self) -> u64 {
        self.global_mem_bytes / (1024 * 1024)
    }

    /// Formats a concise one-line display summary suitable for CLI or desktop selectors.
    #[must_use]
    pub fn summary_line(&self) -> String {
        format!(
            "[{}] {} ({} CUs, {} MiB, {})",
            self.index,
            self.name,
            self.compute_units,
            self.global_mem_mib(),
            self.version
        )
    }
}

/// Lists all available OpenCL GPU devices on the host machine.
pub fn list_devices() -> Result<Vec<GpuDeviceInfo>, GpuError> {
    let lib = OpenClLib::load()?;
    let handles = lib.enumerate_handles()?;
    Ok(handles.into_iter().map(|(info, _)| info).collect())
}

/// RAII wrapper for an OpenCL context + command queue bound to one GPU device.
pub(crate) struct DeviceSession {
    pub(crate) lib: &'static OpenClLib,
    pub(crate) info: GpuDeviceInfo,
    pub(crate) device: ClDeviceId,
    pub(crate) context: ClContext,
    pub(crate) queue: ClCommandQueue,
}

impl DeviceSession {
    pub(crate) fn open(device_index: usize) -> Result<Self, GpuError> {
        let lib = OpenClLib::load()?;
        let handles = lib.enumerate_handles()?;
        if handles.is_empty() {
            return Err(GpuError::NoDevicesAvailable);
        }
        let Some((info, device)) = handles.into_iter().nth(device_index) else {
            return Err(GpuError::DeviceNotFound {
                requested: device_index,
                available: list_devices()?.len(),
            });
        };

        let mut err = CL_SUCCESS;
        // SAFETY: Creating an OpenCL context for a single valid `device` handle.
        let context = unsafe {
            (lib.cl_create_context)(
                ptr::null(),
                1,
                &device,
                ptr::null(),
                ptr::null_mut(),
                &mut err,
            )
        };
        check_cl("clCreateContext", err)?;

        // SAFETY: Creating an in-order OpenCL 1.2 command queue on the valid `context` and `device`.
        let queue = unsafe { (lib.cl_create_command_queue)(context, device, 0, &mut err) };
        if err != CL_SUCCESS || queue.is_null() {
            // SAFETY: Releasing `context` on queue creation failure.
            unsafe {
                (lib.cl_release_context)(context);
            }
            return Err(GpuError::OpenClCall {
                fn_name: "clCreateCommandQueue",
                code: err,
            });
        }

        Ok(Self {
            lib,
            info,
            device,
            context,
            queue,
        })
    }

    pub(crate) fn build_program(&self, source: &str) -> Result<Program, GpuError> {
        let ptr = source.as_ptr().cast::<c_char>();
        let len = source.len();
        let mut err = CL_SUCCESS;
        // SAFETY: Creating an OpenCL program from a valid UTF-8/ASCII source slice.
        let handle = unsafe {
            (self.lib.cl_create_program_with_source)(self.context, 1, &ptr, &len, &mut err)
        };
        check_cl("clCreateProgramWithSource", err)?;

        let prog = Program {
            lib: self.lib,
            handle,
        };

        let opts = CString::new("-cl-std=CL1.2").unwrap_or_default();
        // SAFETY: Building `prog.handle` for `self.device`.
        let rc = unsafe {
            (self.lib.cl_build_program)(
                prog.handle,
                1,
                &self.device,
                opts.as_ptr(),
                ptr::null(),
                ptr::null_mut(),
            )
        };
        if rc != CL_SUCCESS {
            let log = self.program_build_log(prog.handle);
            return Err(GpuError::KernelBuildFailed {
                device: self.info.name.clone(),
                log,
            });
        }
        Ok(prog)
    }

    fn program_build_log(&self, program: ClProgram) -> String {
        let mut size = 0usize;
        // SAFETY: Querying build log byte length for `program`.
        let rc = unsafe {
            (self.lib.cl_get_program_build_info)(
                program,
                self.device,
                CL_PROGRAM_BUILD_LOG,
                0,
                ptr::null_mut(),
                &mut size,
            )
        };
        if rc != CL_SUCCESS || size == 0 {
            return String::from("(no build log)");
        }
        let mut buf = vec![0u8; size];
        // SAFETY: `buf` has length `size` matching the query above.
        let rc = unsafe {
            (self.lib.cl_get_program_build_info)(
                program,
                self.device,
                CL_PROGRAM_BUILD_LOG,
                size,
                buf.as_mut_ptr().cast::<c_void>(),
                ptr::null_mut(),
            )
        };
        if rc != CL_SUCCESS {
            return String::from("(failed to fetch build log)");
        }
        trim_c_string(&buf)
    }

    pub(crate) fn create_buffer(&self, flags: u64, size: usize) -> Result<Buffer, GpuError> {
        let mut err = CL_SUCCESS;
        // SAFETY: Allocating device memory on valid `self.context`.
        let handle = unsafe {
            (self.lib.cl_create_buffer)(self.context, flags, size.max(1), ptr::null_mut(), &mut err)
        };
        check_cl("clCreateBuffer", err)?;
        Ok(Buffer {
            lib: self.lib,
            handle,
            size: size.max(1),
        })
    }

    pub(crate) fn create_buffer_from_bytes(
        &self,
        flags: u64,
        data: &[u8],
    ) -> Result<Buffer, GpuError> {
        let mut err = CL_SUCCESS;
        let alloc_len = data.len().max(1);
        // SAFETY: `CL_MEM_COPY_HOST_PTR` copies `data.len()` bytes synchronously before returning.
        let handle = unsafe {
            (self.lib.cl_create_buffer)(
                self.context,
                flags | CL_MEM_COPY_HOST_PTR,
                alloc_len,
                data.as_ptr().cast_mut().cast::<c_void>(),
                &mut err,
            )
        };
        check_cl("clCreateBuffer(COPY_HOST_PTR)", err)?;
        Ok(Buffer {
            lib: self.lib,
            handle,
            size: alloc_len,
        })
    }

    /// Overwrites every byte of an OpenCL device buffer in VRAM with zeros before release.
    pub(crate) fn zeroize_buffer(&self, buf: &Buffer) {
        static ZEROS: [u8; 65_536] = [0u8; 65_536];
        let mut offset = 0usize;
        while offset < buf.size {
            let chunk = (buf.size - offset).min(ZEROS.len());
            // SAFETY: Blocking write of static zero bytes within `[offset, offset + chunk) <= buf.size`.
            let rc = unsafe {
                (self.lib.cl_enqueue_write_buffer)(
                    self.queue,
                    buf.handle,
                    CL_TRUE,
                    offset,
                    chunk,
                    ZEROS.as_ptr().cast::<c_void>(),
                    0,
                    ptr::null(),
                    ptr::null_mut(),
                )
            };
            if rc != CL_SUCCESS {
                break;
            }
            offset += chunk;
        }
        let _ = self.finish();
    }

    pub(crate) fn write_buffer(&self, buf: &Buffer, data: &[u8]) -> Result<(), GpuError> {
        if data.is_empty() {
            return Ok(());
        }
        // SAFETY: Blocking write copies `data` into `buf.handle` before returning.
        let rc = unsafe {
            (self.lib.cl_enqueue_write_buffer)(
                self.queue,
                buf.handle,
                CL_TRUE,
                0,
                data.len(),
                data.as_ptr().cast::<c_void>(),
                0,
                ptr::null(),
                ptr::null_mut(),
            )
        };
        check_cl("clEnqueueWriteBuffer", rc)
    }

    pub(crate) fn read_buffer(&self, buf: &Buffer, out: &mut [u8]) -> Result<(), GpuError> {
        if out.is_empty() {
            return Ok(());
        }
        // SAFETY: Blocking read fills `out` from `buf.handle` before returning.
        let rc = unsafe {
            (self.lib.cl_enqueue_read_buffer)(
                self.queue,
                buf.handle,
                CL_TRUE,
                0,
                out.len(),
                out.as_mut_ptr().cast::<c_void>(),
                0,
                ptr::null(),
                ptr::null_mut(),
            )
        };
        check_cl("clEnqueueReadBuffer", rc)
    }

    pub(crate) fn enqueue_nd_range(
        &self,
        kernel: &Kernel,
        global_size: usize,
        local_size: Option<usize>,
    ) -> Result<(), GpuError> {
        let local_ptr = match &local_size {
            Some(ls) => ls as *const usize,
            None => ptr::null(),
        };
        // SAFETY: Launching 1D kernel with all kernel arguments bound prior to invocation.
        let rc = unsafe {
            (self.lib.cl_enqueue_nd_range_kernel)(
                self.queue,
                kernel.handle,
                1,
                ptr::null(),
                &global_size,
                local_ptr,
                0,
                ptr::null(),
                ptr::null_mut(),
            )
        };
        check_cl("clEnqueueNDRangeKernel", rc)
    }

    pub(crate) fn flush(&self) -> Result<(), GpuError> {
        // SAFETY: Flushing enqueued commands on a valid command queue.
        let rc = unsafe { (self.lib.cl_flush)(self.queue) };
        check_cl("clFlush", rc)
    }

    pub(crate) fn finish(&self) -> Result<(), GpuError> {
        // SAFETY: Waiting for completion of all commands on a valid command queue.
        let rc = unsafe { (self.lib.cl_finish)(self.queue) };
        check_cl("clFinish", rc)
    }
}

impl Drop for DeviceSession {
    fn drop(&mut self) {
        // SAFETY: Releasing queue before context in reverse creation order.
        unsafe {
            (self.lib.cl_release_command_queue)(self.queue);
            (self.lib.cl_release_context)(self.context);
        }
    }
}

pub(crate) struct Program {
    lib: &'static OpenClLib,
    handle: ClProgram,
}

impl Program {
    pub(crate) fn create_kernel(&self, name: &str) -> Result<Kernel, GpuError> {
        let cname = CString::new(name).map_err(|_| GpuError::OpenClCall {
            fn_name: "clCreateKernel",
            code: -46,
        })?;
        let mut err = CL_SUCCESS;
        // SAFETY: Creating kernel by NUL-terminated ASCII name from compiled program.
        let handle = unsafe { (self.lib.cl_create_kernel)(self.handle, cname.as_ptr(), &mut err) };
        check_cl("clCreateKernel", err)?;
        Ok(Kernel {
            lib: self.lib,
            handle,
        })
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // SAFETY: Releasing owned OpenCL program handle.
        unsafe {
            (self.lib.cl_release_program)(self.handle);
        }
    }
}

pub(crate) struct Kernel {
    lib: &'static OpenClLib,
    handle: ClKernel,
}

impl Kernel {
    pub(crate) fn set_arg_buffer(&self, index: u32, buf: &Buffer) -> Result<(), GpuError> {
        let mem = buf.handle;
        // SAFETY: Binding a `cl_mem` handle to kernel argument `index`.
        let rc = unsafe {
            (self.lib.cl_set_kernel_arg)(
                self.handle,
                index,
                std::mem::size_of::<ClMem>(),
                (&raw const mem).cast::<c_void>(),
            )
        };
        check_cl("clSetKernelArg(buffer)", rc)
    }

    pub(crate) fn set_arg_u32(&self, index: u32, val: u32) -> Result<(), GpuError> {
        // SAFETY: Binding a `cl_uint` scalar to kernel argument `index`.
        let rc = unsafe {
            (self.lib.cl_set_kernel_arg)(
                self.handle,
                index,
                std::mem::size_of::<u32>(),
                (&raw const val).cast::<c_void>(),
            )
        };
        check_cl("clSetKernelArg(u32)", rc)
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        // SAFETY: Releasing owned OpenCL kernel handle.
        unsafe {
            (self.lib.cl_release_kernel)(self.handle);
        }
    }
}

pub(crate) struct Buffer {
    lib: &'static OpenClLib,
    handle: ClMem,
    size: usize,
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: Releasing owned OpenCL buffer handle.
        unsafe {
            (self.lib.cl_release_mem_object)(self.handle);
        }
    }
}

fn check_cl(fn_name: &'static str, code: i32) -> Result<(), GpuError> {
    if code == CL_SUCCESS {
        Ok(())
    } else {
        Err(GpuError::OpenClCall { fn_name, code })
    }
}

fn trim_c_string(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_owned()
}
