//! "Block Discord Analytics": Phoenix sends its tracking events to
//! `/science` and `/metrics` on Discord's API. Rustcord finds those paths
//! in Phoenix's read-only data and, while the switch is on, renames them to
//! a path that does not exist, so the requests go nowhere. Off, the paths
//! are put back.

use std::sync::Mutex;

use rustcord_shared::log;
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

/// The paths, and what each becomes: the same length, so nothing moves.
const PATHS: [&[u8; 8]; 2] = [b"/science", b"/metrics"];
const BLOCKED: &[u8; 8] = b"/_rc_off";

/// A path's address and the bytes it held.
type Spot = (usize, [u8; 8]);
/// Where each path was found, with the path it was.
static FOUND: Mutex<Option<Vec<Spot>>> = Mutex::new(None);

/// Finds the paths on a thread of its own, then applies the switch.
pub fn start(base: usize) {
    let _ = std::thread::Builder::new()
        .name("rustcord-analytics".into())
        .spawn(move || {
            let found = find(base);
            log::append_loader(&format!("event=analytics.found count={}", found.len()));
            if let Ok(mut f) = FOUND.lock() {
                *f = Some(found);
            }
            set(crate::toggles::get("rc.disableAnalytics"));
        });
}

/// Blocks or unblocks the paths.
pub fn set(block: bool) {
    let Ok(found) = FOUND.lock() else {
        return;
    };
    let Some(found) = found.as_ref() else {
        return;
    };
    for (at, original) in found {
        let bytes: &[u8; 8] = if block { BLOCKED } else { original };
        // SAFETY: `at` is eight bytes of Phoenix's image, found by `find`.
        unsafe {
            let mut old = 0;
            if VirtualProtect(*at as *const _, 8, PAGE_READWRITE, &mut old) != 0 {
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), *at as *mut u8, 8);
                VirtualProtect(*at as *const _, 8, old, &mut old);
            }
        }
    }
    log::append_loader(&format!("event=analytics.set blocked={block}"));
}

/// Each path in Phoenix's `.rdata`, but not the end of `/v/science`.
fn find(base: usize) -> Vec<Spot> {
    let Some((start, len)) = rdata(base) else {
        return Vec::new();
    };
    // SAFETY: the section lies inside the loaded image.
    let data = unsafe { core::slice::from_raw_parts(start as *const u8, len) };
    let mut found = Vec::new();
    for path in PATHS {
        let mut i = 1;
        while let Some(n) = data[i..].windows(8).position(|w| w == path) {
            let at = i + n;
            // Literals sit back to back (`POST/science`); only `/v/science`
            // is some other thing.
            if data[at - 1] != b'v' {
                found.push((start + at, *path));
            }
            i = at + 8;
        }
    }
    found
}

/// The address and size of the image's `.rdata` section.
fn rdata(base: usize) -> Option<(usize, usize)> {
    // SAFETY: reads the PE headers of the loaded image at `base`.
    unsafe {
        let pe = base + *((base + 0x3c) as *const u32) as usize;
        let sections = *((pe + 6) as *const u16) as usize;
        let optional = *((pe + 20) as *const u16) as usize;
        let first = pe + 24 + optional;
        (0..sections).find_map(|n| {
            let s = first + n * 40;
            let name = core::slice::from_raw_parts(s as *const u8, 8);
            (name.starts_with(b".rdata")).then(|| {
                let size = *((s + 8) as *const u32) as usize;
                let rva = *((s + 12) as *const u32) as usize;
                (base + rva, size)
            })
        })
    }
}
