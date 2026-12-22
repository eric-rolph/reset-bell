//! Everything that differs between Windows and macOS.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

/// A notification. Clicking it opens `url`.
pub struct Toast {
    pub title: String,
    pub body: String,
    pub footer: String,
    pub url: Option<String>,
    /// A notification replaces an earlier one with the same tag.
    pub tag: &'static str,
    pub silent: bool,
}
