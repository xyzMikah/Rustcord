//! What MessageLogger keeps: the messages seen on the gateway, which of them
//! were deleted, and the old text of each edit. Platform free, so it is
//! tested on its own.

use std::collections::{HashMap, VecDeque};

use serde::Deserialize;

/// How many gateway messages are kept to check deletes and edits against.
const CACHE_MAX: usize = 20_000;

/// A message as the gateway sent it.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub channel: u64,
    pub author: u64,
    pub bot: bool,
    pub content: String,
}

/// One edit: the text before it, and when it was made.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub content: String,
    pub at: String,
}

#[derive(Default)]
pub struct Log {
    seen: HashMap<u64, Seen>,
    order: VecDeque<u64>,
    /// Deleted message -> its channel.
    deleted: HashMap<u64, u64>,
    /// Edited message -> its channel and old texts, oldest first.
    edits: HashMap<u64, (u64, Vec<Edit>)>,
}

/// Who the log ignores, from the plugin's switches.
#[derive(Clone, Default)]
pub struct Rules {
    /// Your signed-in accounts.
    pub me: Vec<u64>,
    pub log_mine: bool,
    pub log_bots: bool,
}

impl Rules {
    /// Whether a message by this author is logged. An unknown author (a
    /// message from before Discord started) is logged.
    pub fn logs(&self, seen: Option<&Seen>) -> bool {
        let Some(seen) = seen else {
            return true;
        };
        if seen.bot && !self.log_bots {
            return false;
        }
        if self.me.contains(&seen.author) && !self.log_mine {
            return false;
        }
        true
    }
}

impl Log {
    pub fn remember(&mut self, id: u64, seen: Seen) {
        if self.seen.insert(id, seen).is_none() {
            self.order.push_back(id);
        }
        while self.order.len() > CACHE_MAX {
            if let Some(old) = self.order.pop_front() {
                self.seen.remove(&old);
            }
        }
    }

    pub fn seen(&self, id: u64) -> Option<&Seen> {
        self.seen.get(&id)
    }

    pub fn mark_deleted(&mut self, id: u64, channel: u64) {
        self.deleted.insert(id, channel);
    }

    /// The channel of a logged deleted message.
    pub fn deleted_channel(&self, id: u64) -> Option<u64> {
        self.deleted.get(&id).copied()
    }

    pub fn is_deleted(&self, id: u64) -> bool {
        self.deleted.contains_key(&id)
    }

    /// Keeps the old text when an edit changes it; updates the cache.
    pub fn edited(&mut self, id: u64, channel: u64, content: &str, at: &str, keep: bool) {
        let Some(seen) = self.seen.get_mut(&id) else {
            return;
        };
        if seen.content == content {
            return;
        }
        let old = core::mem::replace(&mut seen.content, content.to_owned());
        if keep {
            self.edits
                .entry(id)
                .or_insert_with(|| (channel, Vec::new()))
                .1
                .push(Edit {
                    content: old,
                    at: at.to_owned(),
                });
        }
    }

    pub fn edits(&self, id: u64) -> &[Edit] {
        self.edits.get(&id).map_or(&[], |(_, e)| e)
    }

    pub fn clear_message(&mut self, id: u64) {
        self.deleted.remove(&id);
        self.edits.remove(&id);
    }

    /// Forgets the old texts only; a delete mark stays.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn clear_history(&mut self, id: u64) {
        self.edits.remove(&id);
    }

    /// The deleted messages, in `channel` or in all channels.
    pub fn deleted_ids(&self, channel: Option<u64>) -> Vec<u64> {
        self.deleted
            .iter()
            .filter(|&(_, &c)| channel.is_none_or(|ch| ch == c))
            .map(|(&id, _)| id)
            .collect()
    }

    /// What was logged for a message as text: its text when deleted, then
    /// each old text of its edits, oldest first.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn logged_text(&self, id: u64) -> Option<String> {
        let mut parts = Vec::new();
        for edit in self.edits(id) {
            parts.push(edit.content.clone());
        }
        if self.is_deleted(id) || !parts.is_empty() {
            if let Some(seen) = self.seen(id) {
                parts.push(seen.content.clone());
            }
        }
        (!parts.is_empty()).then(|| parts.join("\n"))
    }

    /// The deletes and edits as JSON, for the disk.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn to_json(&self) -> String {
        use serde_json::{Value, json};
        let deleted: Vec<Value> = self
            .deleted
            .iter()
            .map(|(&id, &channel)| {
                let seen = self.seen(id);
                json!({
                    "id": id.to_string(),
                    "channel": channel.to_string(),
                    "author": seen.map_or(0, |s| s.author).to_string(),
                    "content": seen.map_or("", |s| s.content.as_str()),
                })
            })
            .collect();
        let edits: Vec<Value> = self
            .edits
            .iter()
            .map(|(&id, (channel, old))| {
                let seen = self.seen(id);
                json!({
                    "id": id.to_string(),
                    "channel": channel.to_string(),
                    "author": seen.map_or(0, |s| s.author).to_string(),
                    "content": seen.map_or("", |s| s.content.as_str()),
                    "old": old.iter().map(|e| json!({"content": e.content, "at": e.at})).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({ "v": 1, "deleted": deleted, "edits": edits }).to_string()
    }

    /// Adds what `to_json` wrote.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn load_json(&mut self, text: &str) {
        use serde_json::Value;
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let num = |v: &Value, k: &str| v[k].as_str().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_owned();
        let seen = |log: &mut Log, e: &Value, id: u64, channel: u64| {
            if log.seen(id).is_none() {
                log.remember(
                    id,
                    Seen {
                        channel,
                        author: num(e, "author"),
                        bot: false,
                        content: text(e, "content"),
                    },
                );
            }
        };
        for e in v["deleted"].as_array().into_iter().flatten() {
            let (id, channel) = (num(e, "id"), num(e, "channel"));
            if id != 0 {
                seen(self, e, id, channel);
                self.deleted.insert(id, channel);
            }
        }
        for e in v["edits"].as_array().into_iter().flatten() {
            let (id, channel) = (num(e, "id"), num(e, "channel"));
            if id == 0 {
                continue;
            }
            seen(self, e, id, channel);
            let old = e["old"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|o| Edit {
                    content: text(o, "content"),
                    at: text(o, "at"),
                })
                .collect();
            self.edits.insert(id, (channel, old));
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn clear_channel(&mut self, channel: u64) {
        self.deleted.retain(|_, c| *c != channel);
        self.edits.retain(|_, (c, _)| *c != channel);
    }

    pub fn clear_all(&mut self) {
        self.deleted.clear();
        self.edits.clear();
    }

    #[cfg(test)]
    pub fn counts(&self) -> (usize, usize) {
        (self.deleted.len(), self.edits.len())
    }
}

// --- Gateway JSON ---------------------------------------------------------------

fn id(s: &str) -> u64 {
    s.parse().unwrap_or(0)
}

#[derive(Deserialize)]
struct Author {
    id: String,
    #[serde(default)]
    bot: bool,
}

#[derive(Deserialize)]
struct Create {
    id: String,
    channel_id: String,
    author: Option<Author>,
    #[serde(default)]
    content: String,
}

/// `MESSAGE_CREATE`: the message's id and what the cache keeps of it.
pub fn parse_create(json: &str) -> Option<(u64, Seen)> {
    let c: Create = serde_json::from_str(json).ok()?;
    let (author, bot) = c.author.map_or((0, false), |a| (id(&a.id), a.bot));
    Some((
        id(&c.id),
        Seen {
            channel: id(&c.channel_id),
            author,
            bot,
            content: c.content,
        },
    ))
}

#[derive(Deserialize)]
struct Delete {
    id: Option<String>,
    #[serde(default)]
    ids: Vec<String>,
    channel_id: String,
    guild_id: Option<String>,
}

/// `MESSAGE_DELETE` and `MESSAGE_DELETE_BULK`.
#[derive(Debug, PartialEq)]
pub struct Deleted {
    pub ids: Vec<u64>,
    pub channel: u64,
    pub guild: Option<String>,
    channel_raw: String,
}

pub fn parse_delete(json: &str) -> Option<Deleted> {
    let d: Delete = serde_json::from_str(json).ok()?;
    let mut ids: Vec<u64> = d.ids.iter().map(|s| id(s)).collect();
    if let Some(one) = d.id {
        ids.push(id(&one));
    }
    ids.retain(|&i| i != 0);
    Some(Deleted {
        ids,
        channel: id(&d.channel_id),
        guild: d.guild_id,
        channel_raw: d.channel_id,
    })
}

impl Deleted {
    /// A delete for `ids` of `channel`, to send to Phoenix later.
    pub fn new(ids: Vec<u64>, channel: u64, guild: Option<String>) -> Self {
        Self { ids, channel, guild, channel_raw: channel.to_string() }
    }

    /// A `MESSAGE_DELETE_BULK` body for only these ids, for Phoenix to
    /// delete while the rest stay.
    pub fn bulk_json(&self, ids: &[u64]) -> String {
        let ids: Vec<String> = ids.iter().map(u64::to_string).collect();
        let mut body = serde_json::json!({ "ids": ids, "channel_id": self.channel_raw });
        if let Some(g) = &self.guild {
            body["guild_id"] = serde_json::Value::String(g.clone());
        }
        body.to_string()
    }
}

#[derive(Deserialize)]
struct Update {
    id: String,
    channel_id: String,
    content: Option<String>,
    edited_timestamp: Option<String>,
}

/// `MESSAGE_UPDATE`: id, channel, new text and edit time. `None` when the
/// update holds no text (an embed loading, say).
pub fn parse_update(json: &str) -> Option<(u64, u64, String, String)> {
    let u: Update = serde_json::from_str(json).ok()?;
    let content = u.content?;
    Some((
        id(&u.id),
        id(&u.channel_id),
        content,
        u.edited_timestamp.unwrap_or_default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREATE: &str = r#"{"id":"11","channel_id":"5","guild_id":"9","author":{"id":"7","username":"a"},"content":"hello","embeds":[]}"#;

    #[test]
    fn create_is_cached() {
        let (id, seen) = parse_create(CREATE).unwrap();
        assert_eq!(id, 11);
        assert_eq!(seen.channel, 5);
        assert_eq!(seen.author, 7);
        assert!(!seen.bot);
        assert_eq!(seen.content, "hello");
    }

    #[test]
    fn delete_one_and_bulk() {
        let d = parse_delete(r#"{"id":"11","channel_id":"5","guild_id":"9"}"#).unwrap();
        assert_eq!(d.ids, vec![11]);
        assert_eq!(d.channel, 5);
        let b = parse_delete(r#"{"ids":["1","2"],"channel_id":"5"}"#).unwrap();
        assert_eq!(b.ids, vec![1, 2]);
        let body: serde_json::Value = serde_json::from_str(&d.bulk_json(&[11])).unwrap();
        assert_eq!(body["ids"][0], "11");
        assert_eq!(body["channel_id"], "5");
        assert_eq!(body["guild_id"], "9");
    }

    #[test]
    fn edits_keep_old_text() {
        let mut log = Log::default();
        let (id, seen) = parse_create(CREATE).unwrap();
        log.remember(id, seen);
        let (id, ch, text, at) = parse_update(
            r#"{"id":"11","channel_id":"5","content":"hi","edited_timestamp":"2026-12-14T10:00:00+00:00"}"#,
        )
        .unwrap();
        log.edited(id, ch, &text, &at, true);
        assert_eq!(log.edits(11)[0].content, "hello");
        assert_eq!(log.seen(11).unwrap().content, "hi");
        // The same text again is not an edit.
        log.edited(id, ch, "hi", &at, true);
        assert_eq!(log.edits(11).len(), 1);
        assert!(parse_update(r#"{"id":"11","channel_id":"5","embeds":[]}"#).is_none());
    }

    #[test]
    fn rules_and_clearing() {
        let rules = Rules {
            me: vec![7],
            log_mine: false,
            log_bots: false,
        };
        let mine = Seen {
            channel: 5,
            author: 7,
            bot: false,
            content: String::new(),
        };
        let bot = Seen {
            author: 8,
            bot: true,
            ..mine.clone()
        };
        assert!(!rules.logs(Some(&mine)));
        assert!(!rules.logs(Some(&bot)));
        assert!(rules.logs(None));

        let mut log = Log::default();
        log.mark_deleted(1, 5);
        log.mark_deleted(2, 6);
        log.clear_channel(5);
        assert!(!log.is_deleted(1) && log.is_deleted(2));
        log.clear_all();
        assert_eq!(log.counts(), (0, 0));
    }

    #[test]
    fn disk_round_trip() {
        let mut log = Log::default();
        log.remember(1, Seen { channel: 9, author: 5, bot: false, content: "gone".into() });
        log.remember(2, Seen { channel: 8, author: 6, bot: false, content: "old".into() });
        log.mark_deleted(1, 9);
        log.edited(2, 8, "new", "t", true);
        let json = log.to_json();
        let mut back = Log::default();
        back.load_json(&json);
        assert!(back.is_deleted(1));
        assert_eq!(back.logged_text(1).as_deref(), Some("gone"));
        assert_eq!(back.edits(2)[0].content, "old");
        assert_eq!(back.logged_text(2).as_deref(), Some("old\nnew"));
        assert_eq!(back.deleted_ids(Some(9)), vec![1]);
        back.clear_history(2);
        assert!(back.edits(2).is_empty());
    }
}
