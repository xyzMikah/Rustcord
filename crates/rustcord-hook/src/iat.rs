//! Redirecting one imported function of a loaded PE module by rewriting its
//! import address table slot.

use windows_sys::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};

/// # Safety
/// `at` must be readable for 4 bytes.
unsafe fn u32_at(at: usize) -> u32 {
    // SAFETY: forwarded.
    unsafe { (at as *const u32).read_unaligned() }
}

/// # Safety
/// `at` must point at a NUL-terminated string.
unsafe fn name_at<'a>(at: usize) -> &'a [u8] {
    // SAFETY: forwarded.
    unsafe { core::ffi::CStr::from_ptr(at as *const core::ffi::c_char).to_bytes() }
}

/// Points `module`'s import of `function` at `hook` and returns the previous
/// address. `None` if the module does not import it by name.
///
/// # Safety
/// `module` must be the base of a mapped PE32+ image, and `hook` must have the
/// function's ABI.
pub unsafe fn replace_import(module: usize, function: &str, hook: usize) -> Option<usize> {
    // SAFETY: offsets follow the PE32+ layout of the mapped image.
    unsafe {
        let pe = module + u32_at(module + 0x3c) as usize;
        // Optional header, data directory 1: imports.
        let imports = u32_at(pe + 24 + 112 + 8) as usize;
        if imports == 0 {
            return None;
        }
        let mut descriptor = module + imports;
        while u32_at(descriptor + 12) != 0 {
            let names = u32_at(descriptor) as usize;
            let slots = u32_at(descriptor + 16) as usize;
            if names == 0 {
                descriptor += 20;
                continue;
            }
            let mut n = 0;
            loop {
                let entry = ((module + names + n * 8) as *const u64).read_unaligned();
                if entry == 0 {
                    break;
                }
                // The top bit marks an import by ordinal, which has no name.
                if entry >> 63 == 0 && name_at(module + entry as usize + 2) == function.as_bytes() {
                    let slot = (module + slots + n * 8) as *mut usize;
                    let mut old: PAGE_PROTECTION_FLAGS = 0;
                    if VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut old) == 0 {
                        return None;
                    }
                    let previous = slot.read();
                    slot.write(hook);
                    let mut ignored: PAGE_PROTECTION_FLAGS = 0;
                    VirtualProtect(slot.cast(), 8, old, &mut ignored);
                    return Some(previous);
                }
                n += 1;
            }
            descriptor += 20;
        }
        None
    }
}
