use crate::error::{Error, Result};

use super::{LaunchOptions, LaunchReport};

pub fn launch(_options: &LaunchOptions) -> Result<LaunchReport> {
    Err(Error::Unsupported)
}
