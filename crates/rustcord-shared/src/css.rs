//! Reads what a Vencord theme (a `.theme.css` file) makes of Discord's
//! colour tokens.
//!
//! Discord's web client and Phoenix name their colours alike:
//! `--background-base-lower` in CSS is `background-base-lower` in Phoenix's
//! theme. So a theme's colours carry over by name: this takes every custom
//! property set for the whole app (under `:root`, `html`, `body` or
//! `.theme-dark`, through `@media` and `@container` wrappers), resolves its
//! `var()`s and evaluates the colour. Layout, images, fonts and selectors
//! for single components have no counterpart and are left alone.

use std::collections::BTreeMap;

/// Every app-wide custom property set in `text`, in order, and its
/// `@import`s.
#[derive(Debug, Default)]
pub struct Sheet {
    pub imports: Vec<String>,
    pub properties: Vec<(String, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// Top level, or an at-rule that only wraps rules (`@media`).
    Open,
    /// A rule for the whole app.
    App,
    /// Anything else: one component, `@font-face`, `@keyframes`.
    Other,
}

#[must_use]
pub fn read(text: &str) -> Sheet {
    let text = strip_comments(text);
    let mut sheet = Sheet::default();
    let mut stack: Vec<Scope> = Vec::new();
    let mut buf = String::new();
    let mut quote: Option<char> = None;
    let mut parens = 0usize;
    for ch in text.chars() {
        if let Some(q) = quote {
            buf.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                buf.push(ch);
            }
            '(' => {
                parens += 1;
                buf.push(ch);
            }
            ')' => {
                parens = parens.saturating_sub(1);
                buf.push(ch);
            }
            '{' if parens == 0 => {
                let parent = stack.last().copied().unwrap_or(Scope::Open);
                stack.push(scope(buf.trim(), parent));
                buf.clear();
            }
            '}' if parens == 0 => {
                statement(&mut sheet, &buf, stack.last().copied());
                stack.pop();
                buf.clear();
            }
            ';' if parens == 0 => {
                statement(&mut sheet, &buf, stack.last().copied());
                buf.clear();
            }
            _ => buf.push(ch),
        }
    }
    sheet
}

fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start + 2..]
            .find("*/")
            .map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    out.push_str(rest);
    out
}

fn scope(prelude: &str, parent: Scope) -> Scope {
    if let Some(rule) = prelude.strip_prefix('@') {
        let wraps = [
            "media",
            "container",
            "supports",
            "layer",
            "document",
            "-moz-document",
        ]
        .iter()
        .any(|w| rule.starts_with(w));
        return if wraps { parent } else { Scope::Other };
    }
    if parent == Scope::Other {
        return Scope::Other;
    }
    let app = prelude.split(',').map(str::trim).any(|s| {
        s.starts_with(":root")
            || s == "html"
            || s == "*"
            || s == "body"
            || s.starts_with("body:")
            || s.starts_with("body.")
            || s.starts_with(".theme-dark")
            || s.starts_with("html.theme-dark")
            || s.starts_with(".visual-refresh")
    });
    if app || (parent == Scope::App && prelude.starts_with('&') && prelude.len() == 1) {
        Scope::App
    } else {
        Scope::Other
    }
}

fn statement(sheet: &mut Sheet, text: &str, scope: Option<Scope>) {
    let text = text.trim();
    match scope {
        None | Some(Scope::Open) => {
            if let Some(rest) = text.strip_prefix("@import") {
                let rest = rest.trim();
                let url = rest
                    .strip_prefix("url(")
                    .and_then(|r| r.split(')').next())
                    .unwrap_or(rest.split_whitespace().next().unwrap_or(""));
                let url = url.trim().trim_matches(|c| c == '\'' || c == '"');
                if !url.is_empty() {
                    sheet.imports.push(url.to_owned());
                }
            }
        }
        Some(Scope::App) => {
            let Some(rest) = text.strip_prefix("--") else {
                return;
            };
            let Some((name, value)) = rest.split_once(':') else {
                return;
            };
            let value = value.trim();
            let value = value.strip_suffix("!important").unwrap_or(value).trim();
            sheet
                .properties
                .push((name.trim().to_ascii_lowercase(), value.to_owned()));
        }
        Some(Scope::Other) => {}
    }
}

/// The colours (`0xRRGGBBAA`) the sheets, read in order, give `tokens`.
pub fn colours<'a>(
    sheets: &[Sheet],
    tokens: impl IntoIterator<Item = &'a str>,
) -> BTreeMap<String, u32> {
    let mut properties = BTreeMap::new();
    for sheet in sheets {
        for (name, value) in &sheet.properties {
            properties.insert(name.clone(), value.clone());
        }
    }
    let mut out = BTreeMap::new();
    for token in tokens {
        if let Some(value) = properties.get(token)
            && let Some(text) = substitute(&properties, value, 0)
            && let Some(rgba) = colour(&text)
        {
            out.insert(token.to_owned(), pack(rgba));
        }
    }
    out
}

/// A custom property's value as the sheets, read in order, leave it, its
/// `var()`s replaced.
#[must_use]
pub fn property(sheets: &[Sheet], name: &str) -> Option<String> {
    let mut properties = BTreeMap::new();
    for sheet in sheets {
        for (n, v) in &sheet.properties {
            properties.insert(n.clone(), v.clone());
        }
    }
    substitute(&properties, properties.get(name)?, 0)
}

/// The link in `url(...)`, quoted or not.
#[must_use]
pub fn url(value: &str) -> Option<String> {
    let inner = value.trim().strip_prefix("url(")?.strip_suffix(')')?;
    let link = inner.trim().trim_matches(|c| c == '\'' || c == '"').trim();
    (!link.is_empty()).then(|| link.to_owned())
}

/// `value` with every `var()` replaced; `None` if one has no value.
fn substitute(properties: &BTreeMap<String, String>, value: &str, depth: u32) -> Option<String> {
    if depth > 24 {
        return None;
    }
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("var(") {
        out.push_str(&rest[..start]);
        let inner_start = start + 4;
        let end = closing(rest, inner_start)?;
        let inner = &rest[inner_start..end];
        let (name, fallback) = match split_top(inner, ',').as_slice() {
            [name] => (name.trim(), None),
            [name, ..] => (name.trim(), Some(inner[inner.find(',')? + 1..].trim())),
            [] => return None,
        };
        let name = name.strip_prefix("--")?.to_ascii_lowercase();
        let resolved = match properties.get(&name) {
            Some(v) => substitute(properties, v, depth + 1),
            None => None,
        };
        let resolved = match (resolved, fallback) {
            (Some(v), _) => v,
            (None, Some(f)) => substitute(properties, f, depth + 1)?,
            (None, None) => return None,
        };
        out.push_str(&resolved);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// The `)` matching the `(` just before `from`.
fn closing(text: &str, from: usize) -> Option<usize> {
    let mut depth = 1;
    for (i, ch) in text[from..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(from + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// `text` split at `sep` outside parentheses.
fn split_top(text: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (i, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if c == sep && depth == 0 => {
                out.push(&text[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

/// Whitespace-separated parts outside parentheses, `/` its own part.
fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start: Option<usize> = None;
    for (i, ch) in text.char_indices() {
        match ch {
            '(' => {
                depth += 1;
                start.get_or_insert(i);
            }
            ')' => depth -= 1,
            c if depth == 0 && (c.is_whitespace() || c == '/') => {
                if let Some(s) = start.take() {
                    out.push(&text[s..i]);
                }
                if c == '/' {
                    out.push("/");
                }
            }
            _ => {
                start.get_or_insert(i);
            }
        }
    }
    if let Some(s) = start {
        out.push(&text[s..]);
    }
    out
}

// --- Colours ---------------------------------------------------------------------

/// sRGB, 0 to 1, and alpha.
type Rgba = [f32; 4];

fn pack(c: Rgba) -> u32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (b(c[0]) << 24) | (b(c[1]) << 16) | (b(c[2]) << 8) | b(c[3])
}

/// A CSS colour, `var()`s already replaced.
#[must_use]
pub fn colour(text: &str) -> Option<Rgba> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(hex) = text.strip_prefix('#') {
        return from_hex(hex);
    }
    match text.as_str() {
        "transparent" => return Some([0.0; 4]),
        "white" => return Some([1.0, 1.0, 1.0, 1.0]),
        "black" => return Some([0.0, 0.0, 0.0, 1.0]),
        _ => {}
    }
    let open = text.find('(')?;
    if !text.ends_with(')') {
        return None;
    }
    let name = text[..open].trim();
    let inner = &text[open + 1..text.len() - 1];
    match name {
        "rgb" | "rgba" => {
            let (c, a) = channels(inner)?;
            let v = |s: &str| number(s).map(|(n, pct)| if pct { n / 100.0 } else { n / 255.0 });
            Some([v(c[0])?, v(c[1])?, v(c[2])?, alpha(a)?])
        }
        "hsl" | "hsla" => {
            let (c, a) = channels(inner)?;
            let h = angle(c[0])?;
            let s = number(c[1])?.0 / 100.0;
            let l = number(c[2])?.0 / 100.0;
            let [r, g, b] = from_hsl(h, s, l);
            Some([r, g, b, alpha(a)?])
        }
        "oklch" => {
            let (c, a) = channels(inner)?;
            let l = number(c[0]).map(|(n, pct)| if pct { n / 100.0 } else { n })?;
            let ch = number(c[1]).map(|(n, pct)| if pct { n * 0.004 } else { n })?;
            let h = angle(c[2])?.to_radians();
            let [r, g, b] = from_oklab([l, ch * h.cos(), ch * h.sin()]);
            Some([r, g, b, alpha(a)?])
        }
        "oklab" => {
            let (c, a) = channels(inner)?;
            let l = number(c[0]).map(|(n, pct)| if pct { n / 100.0 } else { n })?;
            let ab = |s: &str| number(s).map(|(n, pct)| if pct { n * 0.004 } else { n });
            let [r, g, b] = from_oklab([l, ab(c[1])?, ab(c[2])?]);
            Some([r, g, b, alpha(a)?])
        }
        "color-mix" => mix(inner),
        // A token is one colour: a gradient gives its first stop.
        "linear-gradient" | "radial-gradient" => split_top(inner, ',').iter().find_map(|stop| {
            let w = words(stop.trim());
            w.first().and_then(|c| colour(c))
        }),
        _ => None,
    }
}

fn from_hex(hex: &str) -> Option<Rgba> {
    let digit = |i: usize, n: usize| u32::from_str_radix(hex.get(i..i + n)?, 16).ok();
    let (r, g, b, a) = match hex.len() {
        3 | 4 => (
            digit(0, 1)? * 17,
            digit(1, 1)? * 17,
            digit(2, 1)? * 17,
            if hex.len() == 4 {
                digit(3, 1)? * 17
            } else {
                255
            },
        ),
        6 | 8 => (
            digit(0, 2)?,
            digit(2, 2)?,
            digit(4, 2)?,
            if hex.len() == 8 { digit(6, 2)? } else { 255 },
        ),
        _ => return None,
    };
    Some([
        r as f32 / 255.0,
        g as f32 / 255.0,
        b as f32 / 255.0,
        a as f32 / 255.0,
    ])
}

/// Three channels and an alpha, comma or space separated.
fn channels(inner: &str) -> Option<([&str; 3], Option<&str>)> {
    let commas = split_top(inner, ',');
    if commas.len() >= 3 {
        let c = [commas[0].trim(), commas[1].trim(), commas[2].trim()];
        return Some((c, commas.get(3).map(|s| s.trim())));
    }
    let w = words(inner);
    match w.as_slice() {
        [a, b, c] => Some(([a, b, c], None)),
        [a, b, c, "/", d] => Some(([a, b, c], Some(d))),
        _ => None,
    }
}

/// A number and whether it was a percentage.
fn number(s: &str) -> Option<(f32, bool)> {
    let s = s.trim();
    if let Some(p) = s.strip_suffix('%') {
        return p.trim().parse().ok().map(|n| (n, true));
    }
    if s == "none" {
        return Some((0.0, false));
    }
    s.parse().ok().map(|n| (n, false))
}

fn angle(s: &str) -> Option<f32> {
    let s = s.trim();
    if let Some(d) = s.strip_suffix("deg") {
        return d.parse().ok();
    }
    if let Some(t) = s.strip_suffix("turn") {
        return t.parse::<f32>().ok().map(|t| t * 360.0);
    }
    if let Some(r) = s.strip_suffix("rad") {
        return r.parse::<f32>().ok().map(f32::to_degrees);
    }
    number(s).map(|(n, _)| n)
}

fn alpha(s: Option<&str>) -> Option<f32> {
    match s {
        None => Some(1.0),
        Some(s) => number(s).map(|(n, pct)| if pct { n / 100.0 } else { n }),
    }
}

/// `color-mix(in <space>, a [p%], b [q%])`, premultiplied as CSS mixes.
fn mix(inner: &str) -> Option<Rgba> {
    let parts = split_top(inner, ',');
    let [space, a, b] = parts.as_slice() else {
        return None;
    };
    let space = space
        .trim()
        .strip_prefix("in")?
        .split_whitespace()
        .next()?
        .to_owned();
    let side = |part: &str| -> Option<(Rgba, Option<f32>)> {
        let w = words(part.trim());
        match w.as_slice() {
            [c] => Some((colour(c)?, None)),
            [c, p] if p.ends_with('%') => Some((colour(c)?, Some(number(p)?.0 / 100.0))),
            [p, c] if p.ends_with('%') => Some((colour(c)?, Some(number(p)?.0 / 100.0))),
            _ => None,
        }
    };
    let (ca, pa) = side(a)?;
    let (cb, pb) = side(b)?;
    let (pa, pb) = match (pa, pb) {
        (None, None) => (0.5, 0.5),
        (Some(p), None) => (p, 1.0 - p),
        (None, Some(q)) => (1.0 - q, q),
        (Some(p), Some(q)) => (p, q),
    };
    let sum = pa + pb;
    if sum <= 0.0 {
        return None;
    }
    let (wa, wb, scale) = (pa / sum, pb / sum, sum.min(1.0));
    // Each side in the mixing space, its hue index (if any), achromatic or not.
    let (xa, xb, hue) = match space.as_str() {
        "hsl" => (to_hsl(ca), to_hsl(cb), Some(0)),
        "oklch" => (to_oklch(ca), to_oklch(cb), Some(2)),
        "oklab" => (to_oklab3(ca), to_oklab3(cb), None),
        _ => ([ca[0], ca[1], ca[2]], [cb[0], cb[1], cb[2]], None),
    };
    let alpha = ca[3] * wa + cb[3] * wb;
    if alpha <= 0.0 {
        return Some([0.0; 4]);
    }
    let achromatic = |x: [f32; 3], c: Rgba| -> bool {
        c[3] == 0.0
            || match space.as_str() {
                "hsl" => x[1] < 1e-4,
                "oklch" => x[1] < 1e-4,
                _ => false,
            }
    };
    let mut out = [0.0f32; 3];
    for i in 0..3 {
        if Some(i) == hue {
            let (ha, hb) = (xa[i], xb[i]);
            out[i] = match (achromatic(xa, ca), achromatic(xb, cb)) {
                (true, false) => hb,
                (false, true) | (true, true) => ha,
                (false, false) => {
                    let mut d = hb - ha;
                    if d > 180.0 {
                        d -= 360.0;
                    } else if d < -180.0 {
                        d += 360.0;
                    }
                    (ha + d * wb).rem_euclid(360.0)
                }
            };
        } else {
            out[i] = (xa[i] * ca[3] * wa + xb[i] * cb[3] * wb) / alpha;
        }
    }
    let [r, g, b] = match space.as_str() {
        "hsl" => from_hsl(out[0], out[1], out[2]),
        "oklch" => {
            let h = out[2].to_radians();
            from_oklab([out[0], out[1] * h.cos(), out[1] * h.sin()])
        }
        "oklab" => from_oklab(out),
        _ => out,
    };
    Some([r, g, b, alpha * scale])
}

fn from_hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let h = h.rem_euclid(360.0) / 360.0;
    if s == 0.0 {
        return [l; 3];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let channel = |t: f32| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0)]
}

/// Hue in degrees, saturation and lightness 0 to 1.
fn to_hsl(c: Rgba) -> [f32; 3] {
    let [r, g, b] = [c[0], c[1], c[2]];
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-6 {
        return [0.0, 0.0, l];
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, s, l]
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn gamma(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn to_oklab3(c: Rgba) -> [f32; 3] {
    let [r, g, b] = [linear(c[0]), linear(c[1]), linear(c[2])];
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn to_oklch(c: Rgba) -> [f32; 3] {
    let [l, a, b] = to_oklab3(c);
    [l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)]
}

fn from_oklab([l, a, b]: [f32; 3]) -> [f32; 3] {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let r = 4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_;
    let g = -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_;
    let bl = -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_;
    [
        gamma(r).clamp(0.0, 1.0),
        gamma(g).clamp(0.0, 1.0),
        gamma(bl).clamp(0.0, 1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(css: &str, token: &str) -> Option<u32> {
        colours(&[read(css)], [token]).get(token).copied()
    }

    #[test]
    fn hex_hsl_rgb() {
        assert_eq!(one(":root{--a:#123}", "a"), Some(0x1122_33ff));
        assert_eq!(one(":root{--a:hsl(0, 100%, 50%)}", "a"), Some(0xff00_00ff));
        assert_eq!(
            one(":root{--a:hsla(0, 0%, 100%, 0.5)}", "a"),
            Some(0xffff_ff80)
        );
        assert_eq!(one(":root{--a:rgb(255 0 0 / 50%)}", "a"), Some(0xff00_0080));
    }

    #[test]
    fn vars_and_fallbacks_resolve() {
        let css = ":root{--hue:54; --b:hsl(var(--hue), 100%, 50%);} body{--a:var(--b)} .x{--a:red}";
        assert_eq!(one(css, "a"), one(":root{--a:hsl(54,100%,50%)}", "a"));
        assert_eq!(one(":root{--a:var(--nope, #fff)}", "a"), Some(0xffff_ffff));
        assert_eq!(one(":root{--a:var(--nope)}", "a"), None);
    }

    #[test]
    fn mixing_with_transparent_keeps_the_colour() {
        let c = one(
            ":root{--a:color-mix(in hsl, #ff0000, transparent 80%)}",
            "a",
        )
        .unwrap();
        assert_eq!(c >> 8, 0xff0000);
        assert_eq!(c & 0xff, 51);
    }

    #[test]
    fn component_rules_and_wrappers() {
        let css = "@container root style(--colors: on) { body, .theme-light { --a: #010203; } \
                   .chat_abc { --a: #ffffff; } } @import url('x.css');";
        assert_eq!(one(css, "a"), Some(0x0102_03ff));
        let sheet = read("@import url('https://a/b/midnight.css');\n:root{--a:#000}");
        assert_eq!(sheet.imports, vec!["https://a/b/midnight.css".to_owned()]);
    }

    #[test]
    fn background_image_url() {
        let sheets = [read(
            "body { --background-image-url: url('https://i.example/a.jpeg'); }",
        )];
        let value = property(&sheets, "background-image-url").unwrap();
        assert_eq!(url(&value).as_deref(), Some("https://i.example/a.jpeg"));
        assert_eq!(url("url('')"), None);
    }

    #[test]
    fn oklch_greys_stay_grey() {
        let c = one(":root{--a:oklch(50% 0 0)}", "a").unwrap();
        let (r, g, b) = (c >> 24, (c >> 16) & 0xff, (c >> 8) & 0xff);
        assert!(r == g && g == b && (95..=104).contains(&r), "{r} {g} {b}");
    }
}
