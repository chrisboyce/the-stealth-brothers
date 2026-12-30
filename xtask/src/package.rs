//! Turn a built game directory into the three files of a release.

use crate::{Result, key, required};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use tsb_launcher::GAME_BIN;
use tsb_updater::{MANIFEST_NAME, Manifest, PROTOCOL_VERSION, SIGNATURE_NAME, hex};

/// Per-device files that must never be published.
const FORBIDDEN: [&str; 2] = ["identity.key", "peers.toml"];

pub fn run(args: &[String]) -> Result<()> {
    let build: u32 = required(args, "--build")?.parse()?;
    let revision = required(args, "--revision")?;
    let dir = Path::new(required(args, "--dir")?);
    let out = Path::new(required(args, "--out")?);
    let key = key::load()?;

    if !dir.join(GAME_BIN).is_file() {
        return Err(format!("no {GAME_BIN} in {}", dir.display()).into());
    }
    let archive = archive(dir)?;
    let manifest = Manifest {
        build,
        version: env!("CARGO_PKG_VERSION").into(),
        protocol: PROTOCOL_VERSION,
        revision: revision.into(),
        archive: format!("tsb-{build}-x86_64-linux.tar.zst"),
        size: archive.len() as u64,
        sha256: hex::encode(&Sha256::digest(&archive)),
    };
    let (bytes, signature) = manifest.sign(&key);
    Manifest::verify(&bytes, &signature, &key.verifying_key())?;

    fs::create_dir_all(out)?;
    fs::write(out.join(&manifest.archive), archive)?;
    fs::write(out.join(MANIFEST_NAME), bytes)?;
    fs::write(out.join(SIGNATURE_NAME), signature)?;
    println!(
        "packaged build {build}: {} ({} MB)",
        out.join(&manifest.archive).display(),
        manifest.size / 1_000_000
    );
    Ok(())
}

/// Everything under `dir`, relative, in a stable order.
fn list(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut todo = vec![dir.to_owned()];
    while let Some(d) = todo.pop() {
        for entry in fs::read_dir(d)? {
            let path = entry?.path();
            if FORBIDDEN.iter().any(|f| path.ends_with(f)) {
                return Err(format!("{} must never be published", path.display()).into());
            }
            if path.is_dir() {
                todo.push(path.clone());
            }
            found.push(path.strip_prefix(dir)?.to_owned());
        }
    }
    found.sort();
    Ok(found)
}

/// A tar.zst with no owner names, user IDs or times in it.
fn archive(dir: &Path) -> Result<Vec<u8>> {
    let mut encoder = zstd::Encoder::new(Vec::new(), 19)?;
    encoder.include_checksum(true)?;
    let mut tar = tar::Builder::new(encoder);
    for rel in list(dir)? {
        let path = dir.join(&rel);
        let meta = fs::symlink_metadata(&path)?;
        let mut header = tar::Header::new_gnu();
        if meta.is_dir() {
            header.set_entry_type(tar::EntryType::Directory);
            header.set_mode(0o755);
            header.set_size(0);
            tar.append_data(&mut header, &rel, std::io::empty())?;
        } else if meta.is_file() {
            let executable = meta.permissions().mode() & 0o100 != 0;
            header.set_mode(if executable { 0o755 } else { 0o644 });
            header.set_size(meta.len());
            tar.append_data(&mut header, &rel, fs::File::open(&path)?)?;
        } else {
            return Err(format!("{} is not a file or folder", path.display()).into());
        }
    }
    Ok(tar.into_inner()?.finish()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_per_device_files() {
        let dir = std::env::temp_dir().join(format!("tsb-xtask-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("tsb"), "game").unwrap();
        assert!(archive(&dir).is_ok());
        for name in FORBIDDEN {
            let path = dir.join("nested").join(name);
            fs::write(&path, "secret").unwrap();
            assert!(archive(&dir).is_err());
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
