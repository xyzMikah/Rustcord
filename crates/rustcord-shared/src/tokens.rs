//! Phoenix's colour tokens: its built-in themes are JSON objects of
//! Discord's token names, `"background-base-lower": "#1a1a1eff"`, in name
//! order, which is the order of the colours in its theme struct.

/// The `"name": "#rrggbbaa"` pairs at the start of `text`, up to the
/// object's end, as `(name, 0xRRGGBBAA)`.
#[must_use]
pub fn parse(text: &[u8]) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    let mut at = 0;
    loop {
        while at < text.len() && matches!(text[at], b' ' | b'\n' | b'\r' | b'\t' | b',') {
            at += 1;
        }
        if at >= text.len() || text[at] != b'"' {
            break;
        }
        let Some(end) = text[at + 1..]
            .iter()
            .position(|&b| b == b'"')
            .map(|e| at + 1 + e)
        else {
            break;
        };
        let name = &text[at + 1..end];
        let rest = &text[end + 1..];
        // `: "#` then eight hex digits and a quote.
        if rest.len() < 14 || &rest[..4] != b": \"#" || rest[12] != b'"' {
            break;
        }
        let (Ok(name), Some(colour)) = (
            core::str::from_utf8(name),
            core::str::from_utf8(&rest[4..12])
                .ok()
                .and_then(|h| u32::from_str_radix(h, 16).ok()),
        ) else {
            break;
        };
        if !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            break;
        }
        out.push((name.to_owned(), colour));
        at = end + 1 + 13;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_pairs_until_the_end() {
        let text =
            b"\"a-b\": \"#1a1a1eff\",\n        \"c\": \"#ffffff80\"\n    },\n \"x\": \"#00000000\"";
        assert_eq!(
            super::parse(text),
            vec![("a-b".into(), 0x1a1a_1eff), ("c".into(), 0xffff_ff80)]
        );
    }
}
