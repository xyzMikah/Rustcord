//! Rustcord badges: `docs/badges.json` in the GitHub repo lists badges by
//! Discord user id. Rustcord downloads the whole raw file from GitHub (so
//! GitHub never learns whose profile is open), never a copy built into
//! Rustcord, so a badge pushed to the repo reaches everyone. Pictures load
//! from the raw repo too. If GitHub can't be reached or the file is broken,
//! the last good copy stays in use.
//!
//! Phoenix builds a profile's badge row in one function (`client` crate,
//! `ops\badges.rs` line 1319) that gets the user id and that user's badges as
//! a slice. The hook passes a longer slice instead: Phoenix's own badges,
//! copied bit for bit, then Rustcord's. Phoenix only reads the slice and
//! clones what it keeps, so the copy can be freed right after the call, and
//! Phoenix draws the badges itself, tooltip and all.
//!
//! The address and layout were found on 2.0.101321; the function's first
//! bytes are checked before hooking on any version.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use rustcord_hook::Detour;
use rustcord_shared::{log, paths};

/// Where the list and its pictures live: the raw repo first, the website
/// (the same `docs/` folder) if raw GitHub fails.
const RAW: &str = "https://raw.githubusercontent.com/xyzMikah/Rustcord/main/docs/";
const SOURCES: [&str; 2] = [RAW, "https://xyzmikah.github.io/Rustcord/"];
/// Limits, so a bad edit can't flood a profile.
const MAX_PER_USER: usize = 8;
const MAX_TOOLTIP: usize = 64;
/// How often the list is downloaded again.
const REFRESH: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// `(out, client, user_id, badges, count, ..)`; returns `out`.
const LIST: (usize, &[u8]) = (
    0xb762db0,
    &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0x08, 0x01, 0x00, 0x00,
    ],
);

/// Phoenix's profile badge, 0x98 bytes:
/// `id`, `description`, `icon` (Strings), `link` (None: first word -1),
/// `icon_src` (None: first word -1), then the image URL String at 0x80.
const BADGE_SIZE: usize = 0x98;
const WORDS: usize = BADGE_SIZE / 8;

type ListFn = unsafe extern "C" fn(
    usize, usize, usize, usize, usize, usize, usize, usize, usize, usize, usize, usize,
) -> usize;

static ORIGINAL: OnceLock<ListFn> = OnceLock::new();

/// Each user's Rustcord badges, as Phoenix badges. Their strings are leaked,
/// so a badge Phoenix may still be reading never points at freed memory.
static USERS: RwLock<Option<HashMap<u64, Vec<[usize; WORDS]>>>> = RwLock::new(None);

pub fn install(base: usize, build: &str) {
    // Any Discord version: the byte check below is what keeps this safe. If
    // Discord moved the function, badges are skipped until Rustcord is
    // patched; nothing else is affected.
    let _ = build;
    let (rva, head) = LIST;
    // SAFETY: inside the image's code section.
    let found = unsafe { core::slice::from_raw_parts((base + rva) as *const u8, head.len()) };
    if found != head {
        log::append_loader("event=badges.skip reason=bytes");
        return;
    }
    // SAFETY: the function's start, checked above; Phoenix is suspended.
    match unsafe { Detour::install(base + rva, hook as *const () as usize) } {
        Ok(detour) => {
            // SAFETY: the trampoline runs the original with its ABI.
            let _ =
                ORIGINAL.set(unsafe { core::mem::transmute::<usize, ListFn>(detour.trampoline) });
            core::mem::forget(detour);
            log::append_loader("event=badges.ok");
            start();
        }
        Err(e) => log::append_loader(&format!("event=badges.fail error={e}")),
    }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn hook(
    out: usize,
    client: usize,
    user: usize,
    badges: usize,
    count: usize,
    a6: usize,
    a7: usize,
    a8: usize,
    a9: usize,
    a10: usize,
    a11: usize,
    a12: usize,
) -> usize {
    let original = ORIGINAL.get().expect("set before the hook runs");
    // Never let a Rustcord fault reach Phoenix: on any panic, add nothing.
    let extra = std::panic::catch_unwind(|| {
        USERS
            .read()
            .ok()
            .and_then(|users| users.as_ref()?.get(&(user as u64)).cloned())
    })
    .ok()
    .flatten();
    let Some(extra) = extra.filter(|e| !e.is_empty() && count < 1000) else {
        // SAFETY: forwarded unchanged.
        return unsafe {
            original(out, client, user, badges, count, a6, a7, a8, a9, a10, a11, a12)
        };
    };
    // Rustcord's first, as Vencord's: a full row hides its last behind +N.
    let mut list: Vec<[usize; WORDS]> = Vec::with_capacity(count + extra.len());
    list.extend(extra);
    if count > 0 {
        if badges == 0 || badges % 8 != 0 {
            // SAFETY: forwarded unchanged.
            return unsafe {
                original(out, client, user, badges, count, a6, a7, a8, a9, a10, a11, a12)
            };
        }
        // SAFETY: Phoenix's slice of `count` badges, read only.
        let own = unsafe { core::slice::from_raw_parts(badges as *const [usize; WORDS], count) };
        list.extend_from_slice(own);
    }
    // SAFETY: the same call with a longer slice that outlives it.
    unsafe {
        original(out, client, user, list.as_ptr() as usize, list.len(), a6, a7, a8, a9, a10, a11, a12)
    }
}

/// A String as Phoenix lays it out: capacity, pointer, length. Leaked.
fn string(s: &str) -> [usize; 3] {
    let s: &'static str = Box::leak(s.to_owned().into_boxed_str());
    let ptr = if s.is_empty() { 1 } else { s.as_ptr() as usize };
    [s.len(), ptr, s.len()]
}

fn badge(id: &str, tooltip: &str, image: &str) -> [usize; WORDS] {
    let mut w = [0usize; WORDS];
    w[0..3].copy_from_slice(&string(id));
    w[3..6].copy_from_slice(&string(tooltip));
    w[6..9].copy_from_slice(&string(""));
    w[9] = usize::MAX; // link: None
    w[12] = usize::MAX; // icon_src: None
    w[16..19].copy_from_slice(&string(image));
    w
}

/// Reads `badges.json` into Phoenix badges by user id.
fn parse(text: &str) -> Result<HashMap<u64, Vec<[usize; WORDS]>>, String> {
    let json: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let kinds = json["badges"].as_object().ok_or("no badges")?;
    let users = json["users"].as_object().ok_or("no users")?;
    let mut made: HashMap<&str, [usize; WORDS]> = HashMap::new();
    let mut out = HashMap::new();
    for (id, keys) in users {
        let Ok(id) = id.parse::<u64>() else { continue };
        let mut list = Vec::new();
        for key in keys.as_array().into_iter().flatten().filter_map(|k| k.as_str()) {
            if list.len() == MAX_PER_USER {
                break;
            }
            let Some(kind) = kinds.get(key) else { continue };
            // Only pictures from the repo itself: a relative path in `docs/`.
            let Some(image) = kind["image"].as_str().filter(|i| {
                !i.is_empty()
                    && i.ends_with(".png")
                    && i.chars().all(|c| c.is_ascii_alphanumeric() || "/_-.".contains(c))
                    && !i.contains("..")
                    && !i.starts_with('/')
            }) else {
                continue;
            };
            let tooltip: String = kind["tooltip"]
                .as_str()
                .unwrap_or("Rustcord")
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_TOOLTIP)
                .collect();
            let entry = made.entry(key).or_insert_with(|| {
                badge(&format!("rustcord_{key}"), &tooltip, &format!("{RAW}{image}"))
            });
            list.push(*entry);
        }
        if !list.is_empty() {
            out.insert(id, list);
        }
    }
    Ok(out)
}

fn apply(text: &str, from: &str) -> bool {
    match parse(text) {
        Ok(users) => {
            log::append_loader(&format!("event=badges.loaded from={from} users={}", users.len()));
            if let Ok(mut slot) = USERS.write() {
                *slot = Some(users);
            }
            crate::redraw::all_windows();
            true
        }
        Err(e) => {
            log::append_loader(&format!("event=badges.bad from={from} error={e}"));
            false
        }
    }
}

/// Uses the last good copy at once, then downloads the list now and every
/// half hour.
fn start() {
    let _ = std::thread::Builder::new()
        .name("rustcord-badges".into())
        .spawn(|| {
            let saved = paths::data_dir().join("badges.json");
            let mut last = std::fs::read_to_string(&saved).unwrap_or_default();
            if !last.is_empty() {
                apply(&last, "cache");
            }
            std::thread::sleep(std::time::Duration::from_secs(5));
            loop {
                let temp = std::env::temp_dir().join("rustcord-badges.json");
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                for source in SOURCES {
                    let _ = std::fs::remove_file(&temp);
                    if let Err(e) =
                        crate::net::download(&format!("{source}badges.json?t={stamp}"), &temp)
                    {
                        log::append_loader(&format!(
                            "event=badges.offline source={source} error={e:#x}"
                        ));
                        continue;
                    }
                    let text = std::fs::read_to_string(&temp).unwrap_or_default();
                    if text == last {
                        break;
                    }
                    if apply(&text, source) {
                        let _ = std::fs::write(&saved, &text);
                        last = text;
                        break;
                    }
                }
                std::thread::sleep(REFRESH);
            }
        });
}
