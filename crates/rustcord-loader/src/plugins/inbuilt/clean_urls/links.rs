//! Finding links in a message and taking parts out of their query, with no
//! regex: a link runs from `http://` or `https://` to the next space or `>`.

/// A link split up: everything before `?`, the query's `name=value` parts,
/// and `#...` with its `#`.
pub struct Link<'a> {
    pub base: &'a str,
    pub params: Vec<&'a str>,
    pub fragment: &'a str,
}

impl<'a> Link<'a> {
    pub fn parse(url: &'a str) -> Self {
        let (rest, fragment) = match url.find('#') {
            Some(i) => url.split_at(i),
            None => (url, ""),
        };
        let (base, query) = match rest.find('?') {
            Some(i) => (&rest[..i], &rest[i + 1..]),
            None => (rest, ""),
        };
        let params = query.split('&').filter(|p| !p.is_empty()).collect();
        Self {
            base,
            params,
            fragment,
        }
    }

    /// The host, lower case, without `www.` or a port.
    pub fn host(&self) -> String {
        let after = self.base.split_once("://").map_or(self.base, |(_, r)| r);
        let host = after.split(['/', ':']).next().unwrap_or("");
        let host = host.to_ascii_lowercase();
        host.strip_prefix("www.").map(str::to_owned).unwrap_or(host)
    }

    pub fn name(param: &str) -> &str {
        param.split('=').next().unwrap_or(param)
    }

    /// Keeps only the parts `keep` says yes to.
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.params.retain(|p| keep(Self::name(p)));
    }

    /// Put back together; no `?` when nothing is left after it.
    pub fn join(&self) -> String {
        let mut out = String::from(self.base);
        if !self.params.is_empty() {
            out.push('?');
            out.push_str(&self.params.join("&"));
        }
        out.push_str(self.fragment);
        out
    }
}

/// Runs `fix` on every link in `text`; `None` when nothing changed.
pub fn rewrite(text: &str, fix: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let mut rest = text;
    while let Some(start) = find_link(rest) {
        out.push_str(&rest[..start]);
        let link = &rest[start..];
        let end = link
            .find(|c: char| c.is_whitespace() || c == '>')
            .unwrap_or(link.len());
        let url = &link[..end];
        match fix(url) {
            Some(fixed) if fixed != url => {
                out.push_str(&fixed);
                changed = true;
            }
            _ => out.push_str(url),
        }
        rest = &link[end..];
    }
    out.push_str(rest);
    changed.then_some(out)
}

fn find_link(text: &str) -> Option<usize> {
    let a = text.find("https://");
    let b = text.find("http://");
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}
