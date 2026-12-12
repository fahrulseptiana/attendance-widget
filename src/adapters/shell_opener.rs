//! [`UrlOpener`] backed by `ShellExecuteW`, so the URL opens in the browser the
//! user has actually set as default.

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::HSTRING;

use crate::ports::{OpenError, UrlOpener};

#[derive(Debug, Default, Clone, Copy)]
pub struct ShellUrlOpener;

impl ShellUrlOpener {
    pub fn new() -> Self {
        Self
    }
}

impl UrlOpener for ShellUrlOpener {
    fn open(&self, url: &str) -> Result<(), OpenError> {
        let url = url.trim();
        if url.is_empty() {
            // Never hand an empty target to the shell: `open` would fall back to
            // the current directory in Explorer.
            return Err(OpenError("no URL configured".to_owned()));
        }

        let verb = HSTRING::from("open");
        let target = HSTRING::from(url);

        // SAFETY: verb/target are valid, NUL-terminated HSTRINGs that outlive the
        // call; the remaining optional arguments are passed as `None`.
        let code =
            unsafe { ShellExecuteW(None, &verb, &target, None, None, SW_SHOWNORMAL) }.0 as isize;

        // Documented contract: a value > 32 means success, anything else is an error code.
        if code > 32 {
            Ok(())
        } else {
            Err(OpenError(format!(
                "ShellExecuteW returned error code {code} for {url}"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_an_unconfigured_url_without_touching_the_shell() {
        let opener = ShellUrlOpener::new();
        assert_eq!(
            opener.open("   "),
            Err(OpenError("no URL configured".to_owned()))
        );
        assert!(opener.open("").is_err());
    }
}
