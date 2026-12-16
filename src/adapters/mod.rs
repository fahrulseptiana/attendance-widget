#[cfg(target_os = "windows")]
pub mod activation;
pub mod completion;
pub mod json_config;
#[cfg(target_os = "windows")]
pub mod shell_opener;
#[cfg(target_os = "windows")]
pub mod toast;
pub mod tray;

#[cfg(target_os = "macos")]
pub mod macos;
