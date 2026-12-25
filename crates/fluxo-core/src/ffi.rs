//! The C ABI of the Blood core. All `unsafe` code that calls it lives here.

use std::ffi::{CStr, c_char};

use crate::CoreError;

unsafe extern "C" {
    fn fluxo_read_envelope(
        frame: *const u8,
        frame_len: usize,
        numbers: *mut u64,
        numbers_len: usize,
        name: *mut u8,
        name_len: usize,
    ) -> i64;
    fn blood_last_trap_code() -> i32;
    fn blood_last_trap_msg() -> *const c_char;
}

pub(crate) fn read_envelope(
    frame: &[u8],
    numbers: &mut [u64],
    name: &mut [u8],
) -> Result<i64, CoreError> {
    // SAFETY: each pointer comes with the length of its live slice, the `&mut` slices can't overlap
    // anything, and Blood keeps no pointer after the call.
    let result = unsafe {
        fluxo_read_envelope(
            frame.as_ptr(),
            frame.len(),
            numbers.as_mut_ptr(),
            numbers.len(),
            name.as_mut_ptr(),
            name.len(),
        )
    };
    check_trap()?;
    Ok(result)
}

/// A trap makes the call return zero, so this has to run right after each call, on its thread.
fn check_trap() -> Result<(), CoreError> {
    // SAFETY: both functions only read this thread's trap record.
    let code = unsafe { blood_last_trap_code() };
    if code == 0 {
        return Ok(());
    }
    let message = unsafe { blood_last_trap_msg() };
    let message = if message.is_null() {
        String::new()
    } else {
        // SAFETY: a non-null message is a C string that lives until this thread's next call.
        unsafe { CStr::from_ptr(message) }
            .to_string_lossy()
            .into_owned()
    };
    Err(CoreError::Trap { code, message })
}
