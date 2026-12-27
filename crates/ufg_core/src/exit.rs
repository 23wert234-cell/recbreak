//! SPEC.md 1.11 — process exit codes.
//!
//! `0` is success. The other codes name the failure that ended the process;
//! the OS message box shown with codes 2 and 3 is the renderer's job.

/// Success.
pub const EXIT_OK: i32 = 0;

/// No Vulkan 1.3 adapter and no DirectX 12 fallback (Windows message box).
pub const EXIT_NO_VULKAN: i32 = 2;

/// GPU device lost after the crash file was written.
pub const EXIT_DEVICE_LOST: i32 = 3;

/// Missing or invalid cooked file while in `Boot`.
pub const EXIT_BAD_COOKED_FILE: i32 = 4;

/// `--smoke-test` failed (SPEC.md 1.13).
pub const EXIT_SMOKE_TEST: i32 = 5;
