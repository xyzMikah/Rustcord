//! CleanURLs, after Vencord's `src/plugins/clearURLs` (GPL-3.0-or-later):
//! removes tracking parts from links you send, YouTube's included.
//!
//! Vencord downloads the ClearURLs rule list and runs it on each message
//! before it is sent. Rustcord keeps the common rules built in (the `utm_`
//! family, click ids and a few sites' own) and runs them at the same point:
//! the step Phoenix's message box calls with the message text, which it
//! only reads. A cleaned copy goes in its place for that one call.
//!
//! YouTube links lose everything after `?` except what says which video,
//! list or start time.
//! The address is for 2.0.101321 and is checked byte for byte first.

pub mod links;

use std::sync::OnceLock;

use rustcord_hook::Detour;
use rustcord_shared::log;

use crate::plugins::Plugin;
use crate::toggles;
use links::Link;

pub static PLUGIN: Plugin = Plugin {
    name: "CleanURLs",
    description: "Removes tracking from links you send, YouTube links included",
    enabled: "plugins.CleanURLs.enabled",
    restart: false,
    settings: &[],
    authors: &[
        crate::pages::ADRYD,
        crate::pages::THOROREN,
        crate::pages::MK,
    ],
    user: false,
    short: OnceLock::new(),
};

const BUILD: &str = "2.0.101321";

/// The message box's submit: `(out, client, channel, text, text_len)`.
const SUBMIT: (usize, &[u8]) = (
    0xf1349a4,
    &[
        0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x58, 0x4c, 0x89,
        0xce,
    ],
);

type SubmitFn = unsafe extern "C" fn(usize, usize, usize, *const u8, usize, usize) -> usize;

static ORIGINAL: OnceLock<SubmitFn> = OnceLock::new();

pub fn install(base: usize, build: &str) {
    if build != BUILD {
        log::append_loader("event=cleanurls.skip reason=build");
        return;
    }
    let (rva, head) = SUBMIT;
    // SAFETY: inside the image's code section.
    let found = unsafe { core::slice::from_raw_parts((base + rva) as *const u8, head.len()) };
    if found != head {
        log::append_loader("event=cleanurls.skip reason=bytes");
        return;
    }
    // SAFETY: the function's start, checked above; Phoenix is suspended.
    match unsafe { Detour::install(base + rva, hook as *const () as usize) } {
        Ok(detour) => {
            // SAFETY: the trampoline runs the original with its ABI.
            let _ =
                ORIGINAL.set(unsafe { core::mem::transmute::<usize, SubmitFn>(detour.trampoline) });
            core::mem::forget(detour);
            log::append_loader("event=cleanurls.ok");
        }
        Err(e) => log::append_loader(&format!("event=cleanurls.fail error={e}")),
    }
}

unsafe extern "C" fn hook(
    out: usize,
    client: usize,
    channel: usize,
    text: *const u8,
    len: usize,
    a6: usize,
) -> usize {
    let original = ORIGINAL.get().expect("set before the hook runs");
    let cleaned = if toggles::get(PLUGIN.enabled) && !text.is_null() && len > 0 && len < 1 << 20 {
        // SAFETY: Phoenix passes the message as a `&str`: pointer, length.
        let bytes = unsafe { core::slice::from_raw_parts(text, len) };
        core::str::from_utf8(bytes).ok().and_then(clean)
    } else {
        None
    };
    match cleaned {
        // SAFETY: forwarded, with the cleaned copy alive for the whole call.
        Some(s) => unsafe { original(out, client, channel, s.as_ptr(), s.len(), a6) },
        // SAFETY: forwarded unchanged.
        None => unsafe { original(out, client, channel, text, len, a6) },
    }
}

/// The message with its links cleaned, or `None` when nothing changed.
pub fn clean(text: &str) -> Option<String> {
    links::rewrite(text, |url| {
        let mut link = Link::parse(url);
        let host = link.host();
        if is_youtube(&host) {
            link.retain(|name| matches!(name, "v" | "list" | "index" | "t"));
        } else {
            let site = site_rules(&host);
            link.retain(|name| !is_tracking(name) && !site.contains(&name));
        }
        Some(link.join())
    })
}

fn is_youtube(host: &str) -> bool {
    matches!(
        host,
        "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtu.be"
    )
}

/// Tracking parts used on any site, from ClearURLs' global rules.
fn is_tracking(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("utm_")
        || name.starts_with("ga_")
        || matches!(
            name.as_str(),
            "fbclid"
                | "gclid"
                | "gclsrc"
                | "dclid"
                | "gbraid"
                | "wbraid"
                | "msclkid"
                | "yclid"
                | "twclid"
                | "ttclid"
                | "li_fat_id"
                | "igshid"
                | "mc_cid"
                | "mc_eid"
                | "_hsenc"
                | "_hsmi"
                | "__hssc"
                | "__hstc"
                | "__hsfp"
                | "hsctatracking"
                | "mkt_tok"
                | "oly_anon_id"
                | "oly_enc_id"
                | "rb_clickid"
                | "s_cid"
                | "vero_conv"
                | "vero_id"
                | "wickedid"
                | "_openstat"
                | "spm"
                | "sc_cid"
        )
}

/// A site's own tracking parts, as ClearURLs lists them for it.
fn site_rules(host: &str) -> &'static [&'static str] {
    let on = |site: &str| host == site || host.ends_with(&format!(".{site}"));
    if on("twitter.com") || on("x.com") {
        &["s", "t", "ref_src", "ref_url"]
    } else if on("spotify.com") {
        &["si", "context", "nd"]
    } else if on("instagram.com") {
        &["igsh", "igshid", "img_index"]
    } else if on("tiktok.com") {
        &[
            "_r",
            "_t",
            "is_from_webapp",
            "sender_device",
            "is_copy_url",
            "u_code",
            "share_app_id",
        ]
    } else if on("reddit.com") {
        &["share_id", "ref", "ref_source", "rdt"]
    } else if on("amazon.com") || on("amazon.co.uk") || on("amazon.de") {
        &[
            "ref",
            "ref_",
            "pd_rd_r",
            "pd_rd_w",
            "pd_rd_wg",
            "pf_rd_p",
            "pf_rd_r",
            "psc",
            "th",
            "linkCode",
            "tag",
            "_encoding",
            "content-id",
            "crid",
            "sprefix",
            "qid",
        ]
    } else if on("facebook.com") {
        &["mibextid", "rdid", "share_url", "sfnsn"]
    } else if on("linkedin.com") {
        &["trk", "trkinfo", "lipi", "trackingid", "refid", "rcm"]
    } else {
        &[]
    }
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn removes_utm_and_question_mark() {
        assert_eq!(
            clean("see https://example.com/a?utm_source=x&utm_medium=y now").as_deref(),
            Some("see https://example.com/a now")
        );
    }

    #[test]
    fn keeps_real_parts() {
        assert_eq!(
            clean("https://example.com/search?q=cats&fbclid=abc#top").as_deref(),
            Some("https://example.com/search?q=cats#top")
        );
    }

    #[test]
    fn site_rules() {
        assert_eq!(
            clean("https://open.spotify.com/track/1?si=abc").as_deref(),
            Some("https://open.spotify.com/track/1")
        );
        assert_eq!(
            clean("https://x.com/a/status/1?s=20&t=xyz").as_deref(),
            Some("https://x.com/a/status/1")
        );
    }

    #[test]
    fn leaves_clean_text_alone() {
        assert_eq!(clean("hello https://example.com/a?q=1"), None);
        assert_eq!(clean("no links here"), None);
    }

    #[test]
    fn angle_brackets_stay() {
        assert_eq!(
            clean("<https://example.com/?utm_source=x>").as_deref(),
            Some("<https://example.com/>")
        );
    }

    #[test]
    fn youtube_short() {
        assert_eq!(
            clean("https://youtube.com/shorts/loJjZZQOhZo?si=CN_78IulrG-eY5g0").as_deref(),
            Some("https://youtube.com/shorts/loJjZZQOhZo")
        );
    }

    #[test]
    fn youtube_watch_keeps_video_and_time() {
        assert_eq!(
            clean("https://www.youtube.com/watch?v=abc&pp=xyz&si=1&t=42&feature=shared").as_deref(),
            Some("https://www.youtube.com/watch?v=abc&t=42")
        );
        assert_eq!(
            clean("https://youtu.be/abc?si=def").as_deref(),
            Some("https://youtu.be/abc")
        );
    }
}
