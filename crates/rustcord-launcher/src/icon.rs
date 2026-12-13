//! Writes an `.ico` file's images into a program's resources.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
};

const RT_ICON: usize = 3;
const RT_GROUP_ICON: usize = 14;

/// Image data and the group directory that names it, from `.ico` bytes.
fn split(ico: &[u8]) -> Option<(Vec<&[u8]>, Vec<u8>)> {
    let count = u16::from_le_bytes(ico.get(4..6)?.try_into().ok()?);
    let mut group = ico.get(0..6)?.to_vec();
    let mut images = Vec::with_capacity(usize::from(count));
    for n in 0..usize::from(count) {
        let entry = ico.get(6 + 16 * n..22 + 16 * n)?;
        let size = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        images.push(ico.get(offset..offset.checked_add(size)?)?);
        // The group entry is the file entry with an id in place of the offset.
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&u16::try_from(n + 1).ok()?.to_le_bytes());
    }
    Some((images, group))
}

pub fn embed(exe: &Path, ico: &[u8]) -> Result<(), String> {
    let (images, group) = split(ico).ok_or("not an icon file")?;
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated path; every buffer passed outlives its call.
    unsafe {
        let update = BeginUpdateResourceW(path.as_ptr(), 0);
        if update.is_null() {
            return Err(format!("Windows error {}", GetLastError()));
        }
        let mut ok = true;
        for (n, image) in images.iter().enumerate() {
            ok &= UpdateResourceW(
                update,
                RT_ICON as *const u16,
                (n + 1) as *const u16,
                0,
                image.as_ptr().cast(),
                image.len() as u32,
            ) != 0;
        }
        ok &= UpdateResourceW(
            update,
            RT_GROUP_ICON as *const u16,
            core::ptr::without_provenance(1),
            0,
            group.as_ptr().cast(),
            group.len() as u32,
        ) != 0;
        if EndUpdateResourceW(update, i32::from(!ok)) == 0 || !ok {
            return Err(format!("Windows error {}", GetLastError()));
        }
    }
    Ok(())
}
