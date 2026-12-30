//! The update signing key: 32 random bytes as hex, kept outside the repo.

use crate::Result;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use tsb_updater::{SigningKey, hex};

/// `TSB_SIGNING_KEY` overrides the place, for trials with a throwaway key.
fn path() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("TSB_SIGNING_KEY") {
        return Ok(p.into());
    }
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(PathBuf::from(home).join(".config/tsb/keys/update-signing.key"))
}

pub fn generate() -> Result<()> {
    let path = path()?;
    let dir = path.parent().ok_or("the key path has no folder")?;
    fs::create_dir_all(dir)?;
    if dir
        .canonicalize()?
        .ancestors()
        .any(|d| d.join(".jj").exists())
    {
        return Err("refusing to write a private key inside a repo".into());
    }
    let mut seed = [0; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut seed)?;
    // Never replaces a key: the installed games trust only the one they know.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    writeln!(file, "{}", hex::encode(&seed))?;
    file.sync_all()?;
    println!("created {}", path.display());
    println!("Back it up now. Without it, every Deck needs a manual reinstall.");
    Ok(())
}

pub fn load() -> Result<SigningKey> {
    let path = path()?;
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let seed =
        hex::decode(text.trim()).ok_or_else(|| format!("{} is not a key", path.display()))?;
    Ok(SigningKey::from_bytes(&seed))
}

pub fn print_public() -> Result<()> {
    println!("{}", hex::encode(load()?.verifying_key().as_bytes()));
    Ok(())
}
