//! Downloads, through Windows' own web stack.

/// Downloads `url` to `to`; the Windows error code on failure.
pub fn download(url: &str, to: &std::path::Path) -> Result<(), i32> {
    #[link(name = "urlmon")]
    unsafe extern "system" {
        fn URLDownloadToFileW(
            caller: *mut core::ffi::c_void,
            url: *const u16,
            file: *const u16,
            reserved: u32,
            callback: *mut core::ffi::c_void,
        ) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let file = wide(&to.to_string_lossy());
    // SAFETY: two NUL-terminated strings; no caller or callback.
    let result = unsafe {
        URLDownloadToFileW(
            core::ptr::null_mut(),
            wide(url).as_ptr(),
            file.as_ptr(),
            0,
            core::ptr::null_mut(),
        )
    };
    if result == 0 { Ok(()) } else { Err(result) }
}
