//! Rustcord's notifications: shown as a Windows notification and kept in
//! the notification log (`notifications.log`, newest last), each as the
//! Notification Settings popup's switches allow.

use std::sync::Mutex;

use rustcord_shared::{log, paths};

/// Notifications kept in the log.
const KEEP: usize = 100;
/// The log's lines, as shown, with how many lines they were read from.
static SHOWN: Mutex<Option<(u64, &'static [Entry])>> = Mutex::new(None);
/// Bumped whenever the log changes, so the popup reads it again.
static CHANGED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);

/// One notification, as the log popup shows it.
pub struct Entry {
    pub when: &'static str,
    pub title: &'static str,
    pub body: &'static str,
}

fn file() -> std::path::PathBuf {
    paths::data_dir().join("notifications.log")
}

/// Shows and logs a notification, as switched on, from a thread of its own.
pub fn send(title: &str, body: &str) {
    let (title, body) = (title.to_owned(), body.to_owned());
    let _ = std::thread::Builder::new()
        .name("rustcord-notify".into())
        .spawn(move || {
            log::append_loader(&format!("event=notify title={title}"));
            if crate::toggles::get("rc.notify.log") {
                remember(&title, &body);
            }
            if crate::toggles::get("rc.notify.show") {
                #[cfg(windows)]
                show(&title, &body);
            }
        });
}

fn remember(title: &str, body: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let mut lines: Vec<String> = std::fs::read_to_string(file())
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    lines.push(format!("{now}\t{}\t{}", clean(title), clean(body)));
    let skip = lines.len().saturating_sub(KEEP);
    let text: String = lines[skip..].iter().map(|l| format!("{l}\n")).collect();
    let _ = std::fs::create_dir_all(paths::data_dir());
    let _ = std::fs::write(file(), text);
    CHANGED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    crate::redraw::all_windows();
}

/// Empties the notification log.
pub fn clear() {
    let _ = std::fs::remove_file(file());
    CHANGED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    crate::redraw::all_windows();
}

/// The logged notifications, newest first.
pub fn entries() -> &'static [Entry] {
    let changed = CHANGED.load(core::sync::atomic::Ordering::Relaxed);
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, entries)) = *shown
        && at == changed
    {
        return entries;
    }
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let mut entries: Vec<Entry> = std::fs::read_to_string(file())
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let secs: u64 = parts.next()?.parse().ok()?;
            Some(Entry {
                when: leak(ago(secs)),
                title: leak(parts.next()?.to_owned()),
                body: leak(parts.next().unwrap_or("").to_owned()),
            })
        })
        .collect();
    entries.reverse();
    let entries: &'static [Entry] = Box::leak(entries.into_boxed_slice());
    *shown = Some((changed, entries));
    entries
}

/// How long ago `secs` (Unix time) was, in words.
fn ago(secs: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let d = now.saturating_sub(secs);
    match d {
        0..60 => "Just now".into(),
        60..3600 => format!("{} min ago", d / 60),
        3600..86_400 => format!("{} h ago", d / 3600),
        _ => format!("{} days ago", d / 86_400),
    }
}

/// A Windows notification from Discord's window, with Discord's icon.
#[cfg(windows)]
fn show(title: &str, body: &str) {
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_INFO, NIF_TIP, NIIF_USER, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;

    let window = crate::backdrop::find_target();
    if window.is_null() {
        return;
    }
    fn put(to: &mut [u16], text: &str) {
        let wide: Vec<u16> = text.encode_utf16().take(to.len() - 1).collect();
        to[..wide.len()].copy_from_slice(&wide);
        to[wide.len()] = 0;
    }
    // SAFETY: plain shell calls with a filled-in, zeroed struct.
    unsafe {
        let mut data: NOTIFYICONDATAW = core::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        // Its own icon each, so notifications close together all show.
        static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0x5243);
        data.uID = NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        data.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
        let mut icon = wm::SendMessageW(window, wm::WM_GETICON, wm::ICON_SMALL as usize, 0);
        if icon == 0 {
            icon = wm::GetClassLongPtrW(window, wm::GCLP_HICONSM) as isize;
        }
        data.hIcon = icon as _;
        data.hBalloonIcon = icon as _;
        data.dwInfoFlags = NIIF_USER;
        put(&mut data.szTip, "Rustcord");
        put(&mut data.szInfoTitle, title);
        put(&mut data.szInfo, body);
        if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
            log::append_loader("event=notify.show_failed");
            return;
        }
        // The icon only carries the notification; it goes once it has shown.
        std::thread::sleep(std::time::Duration::from_secs(12));
        Shell_NotifyIconW(NIM_DELETE, &data);
    }
}
