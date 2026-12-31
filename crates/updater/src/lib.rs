//! Self-updating (PLAN.md section 6): fetch a signed manifest, download the
//! archive it names, check it, unpack it next to the installed version and
//! switch to it. Any failure leaves the installed version as it was.

pub mod client;
pub mod hex;
pub mod install;
pub mod manifest;

pub use client::{Config, Outcome, Status, Updater};
pub use ed25519_dalek::{SigningKey, VerifyingKey};
pub use manifest::Manifest;

/// The network protocol this source speaks. Goes in the manifest, and in the
/// ALPN from M2 on.
pub const PROTOCOL_VERSION: u32 = 5;

pub const MANIFEST_NAME: &str = "manifest.json";
pub const SIGNATURE_NAME: &str = "manifest.json.sig";

/// Every failure ends the same way for the player (keep what is installed), so
/// a message for the log is all an error needs.
#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self(format!("file error: {e}"))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error(msg.into()))
}
