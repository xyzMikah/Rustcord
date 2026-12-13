use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("not a usable PE32+ image: {0}")]
    Malformed(&'static str),
    #[error("{what}: no match")]
    Missing { what: &'static str },
    #[error("{what}: {count} matches, expected one")]
    Ambiguous { what: &'static str, count: usize },
}

pub type Result<T> = std::result::Result<T, Error>;

/// Exactly one candidate, or an error naming the locator.
pub fn one<T>(mut found: Vec<T>, what: &'static str) -> Result<T> {
    match found.len() {
        0 => Err(Error::Missing { what }),
        1 => Ok(found.pop().unwrap()),
        count => Err(Error::Ambiguous { what, count }),
    }
}
