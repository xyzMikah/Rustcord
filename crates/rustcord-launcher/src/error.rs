use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Phoenix is not installed: no usable phoenix-* build under {0}")]
    NoInstall(PathBuf),

    #[error("could not read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("could not parse {path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("the current executable has no parent directory: {0}")]
    NoParent(PathBuf),

    #[error("the loader DLL is missing at {0}")]
    LoaderMissing(PathBuf),

    #[error("could not start Phoenix (Windows error {0}). Is Phoenix already running?")]
    Start(u32),

    #[error("could not inject the loader (Windows error {0})")]
    Inject(u32),

    #[error("the loader was loaded but returned null")]
    LoaderRejected,

    #[error("could not scan Discord.exe: {0}")]
    Scan(String),

    #[error("Discord's original launcher is missing at {0}; reinstall Discord")]
    NoOriginal(PathBuf),

    #[error("this build only supports Windows x64")]
    Unsupported,
}

pub type Result<T> = std::result::Result<T, Error>;
