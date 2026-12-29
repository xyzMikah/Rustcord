//! Keeps GIFs playing on NVIDIA cards.
//!
//! Phoenix plays animated nameplates and other see-through VP9 clips on two
//! Windows VP9 decoders each. Closing one while another opens can deadlock
//! NVIDIA's driver (`nvwgf2umx.dll`) inside `D3D11CreateDevice`. From then on
//! every GIF fails with "the D3D11 device make is stuck in the driver", until
//! Discord restarts.
//!
//! Phoenix refuses Windows' VP9 decoder when its version is below 1.1 and
//! plays those clips with its own software decoder. It asks Windows for the
//! installed version, so Rustcord answers 0.0.0.0. GIFs are H.264 and stay on
//! the graphics card; calls have their own check, which is left alone.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use rustcord_shared::log;

const IMPORT: &str = "GetPackagesByPackageFamily";
const VP9_FAMILY: &str = "Microsoft.VP9VideoExtensions_8wekyb3d8bbwe";

type GetPackages =
    unsafe extern "system" fn(*const u16, *mut u32, *mut *mut u16, *mut u32, *mut u16) -> u32;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

/// Call from `DllMain` while Phoenix is suspended.
pub fn install(base: usize) {
    if !has_nvidia_driver() {
        log::append_loader("event=video.skip reason=no_nvidia");
        return;
    }
    // SAFETY: `base` is the mapped Phoenix image and `hook` has the import's
    // ABI. No Phoenix thread runs yet, so `ORIGINAL` is stored in time.
    let previous =
        unsafe { rustcord_hook::replace_import(base, IMPORT, hook as *const () as usize) };
    match previous {
        Some(address) => {
            ORIGINAL.store(address, Ordering::Release);
            log::append_loader("event=video.ok");
        }
        None => log::append_loader("event=video.skip reason=no_import"),
    }
}

/// NVIDIA's driver puts `nvapi64.dll` in System32.
fn has_nvidia_driver() -> bool {
    std::env::var_os("SystemRoot").is_some_and(|root| {
        let system = Path::new(&root).join("System32");
        system.join("nvapi64.dll").is_file()
    })
}

unsafe extern "system" fn hook(
    family: *const u16,
    count: *mut u32,
    names: *mut *mut u16,
    length: *mut u32,
    buffer: *mut u16,
) -> u32 {
    // SAFETY: set in `install` before Phoenix runs; it is the import itself.
    let original: GetPackages = unsafe { core::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    // SAFETY: the caller's arguments.
    let result = unsafe { original(family, count, names, length, buffer) };
    // The first call only asks for the sizes, with no buffer.
    if result != 0 || buffer.is_null() || length.is_null() {
        return result;
    }
    // SAFETY: a NUL-terminated family name, which the call above accepted.
    if !unsafe { is_vp9(family) } {
        return result;
    }
    // SAFETY: the call succeeded, so it wrote `*length` units to `buffer`.
    zero_versions(unsafe { core::slice::from_raw_parts_mut(buffer, *length as usize) });
    log::append_loader("event=video.vp9 decoder=software");
    result
}

/// # Safety
/// `family` must be NUL-terminated.
unsafe fn is_vp9(family: *const u16) -> bool {
    let wanted = VP9_FAMILY.encode_utf16().chain(Some(0));
    // SAFETY: stops at the first difference, so never past the terminator.
    wanted
        .enumerate()
        .all(|(i, unit)| unsafe { *family.add(i) } == unit)
}

/// Turns the version in each `Name_1.2.48.0_x64__publisher` into zeros,
/// digit for digit. The names are NUL-terminated, one after another.
fn zero_versions(names: &mut [u16]) {
    for name in names.split_mut(|&u| u == 0) {
        if let Some(version) = name.split_mut(|&u| u == u16::from(b'_')).nth(1) {
            for unit in version {
                if (u16::from(b'0')..=u16::from(b'9')).contains(unit) {
                    *unit = u16::from(b'0');
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeroes_only_the_version() {
        let mut names: Vec<u16> = "Microsoft.VP9VideoExtensions_1.2.48.0_x64__8wekyb3d8bbwe\0\
             Microsoft.VP9VideoExtensions_2.10.3.0_x86__8wekyb3d8bbwe\0"
            .encode_utf16()
            .collect();
        zero_versions(&mut names);
        assert_eq!(
            String::from_utf16(&names).unwrap(),
            "Microsoft.VP9VideoExtensions_0.0.00.0_x64__8wekyb3d8bbwe\0\
             Microsoft.VP9VideoExtensions_0.00.0.0_x86__8wekyb3d8bbwe\0"
        );
    }

    #[test]
    fn matches_only_the_vp9_family() {
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        // SAFETY: NUL-terminated strings.
        unsafe {
            assert!(is_vp9(wide(VP9_FAMILY).as_ptr()));
            assert!(!is_vp9(wide("Microsoft.VP9VideoExtensions").as_ptr()));
            assert!(!is_vp9(
                wide("Microsoft.AV1VideoExtension_8wekyb3d8bbwe").as_ptr()
            ));
        }
    }
}
