//! [`UrlOpener`] backed by `/usr/bin/open`, so the URL opens in the browser the
//! user has set as default.

use std::process::Command;

use crate::ports::{OpenError, UrlOpener};

const OPEN: &str = "/usr/bin/open";

#[derive(Debug, Default, Clone, Copy)]
pub struct MacUrlOpener;

impl MacUrlOpener {
    pub fn new() -> Self {
        Self
    }
}

impl UrlOpener for MacUrlOpener {
    fn open(&self, url: &str) -> Result<(), OpenError> {
        let url = url.trim();
        if url.is_empty() {
            return Err(OpenError("no URL configured".to_owned()));
        }

        let output = Command::new(OPEN)
            .arg(url)
            .output()
            .map_err(|err| OpenError(format!("cannot run {OPEN}: {err}")))?;

        if output.status.success() {
            return Ok(());
        }

        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        let status = output.status;
        Err(OpenError(if detail.is_empty() {
            format!("{OPEN} exited with {status} for {url}")
        } else {
            format!("{OPEN} exited with {status} for {url}: {detail}")
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_an_unconfigured_url_without_touching_the_shell() {
        let opener = MacUrlOpener::new();
        assert_eq!(
            opener.open("   "),
            Err(OpenError("no URL configured".to_owned()))
        );
        assert!(opener.open("").is_err());
    }
}
