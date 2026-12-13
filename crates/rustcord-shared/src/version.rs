//! Phoenix build directories are named `phoenix-<major>.<minor>.<build>`.

use std::fmt;

const PREFIX: &str = "phoenix-";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PhoenixVersion {
    parts: [u32; 3],
}

impl PhoenixVersion {
    pub fn parse_dir_name(name: &str) -> Option<Self> {
        let rest = name.strip_prefix(PREFIX)?;
        let mut parts = [0u32; 3];
        let mut count = 0;
        for (index, piece) in rest.split('.').enumerate() {
            if index == parts.len() {
                return None;
            }
            parts[index] = piece.parse().ok()?;
            count += 1;
        }
        (count >= 2).then_some(Self { parts })
    }

    pub fn parts(&self) -> [u32; 3] {
        self.parts
    }
}

impl fmt::Display for PhoenixVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.parts[0], self.parts[1], self.parts[2])
    }
}

impl Ord for PhoenixVersion {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.parts.cmp(&other.parts)
    }
}

impl PartialOrd for PhoenixVersion {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
