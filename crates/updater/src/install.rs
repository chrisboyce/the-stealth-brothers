//! Unpack a checked archive and switch to it.
//!
//! Everything is flushed to disk before the step that depends on it, so losing
//! power at any point leaves `current` on a complete build.

use crate::{Error, Result, err};
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use tsb_launcher::{GAME_BIN, Install};

/// Scratch space on the same filesystem as `versions/`, emptied on every use.
pub fn work_dir(install: &Install) -> PathBuf {
    install.home.join("update")
}

pub fn fresh_work_dir(install: &Install) -> Result<PathBuf> {
    let dir = work_dir(install);
    match fs::remove_dir_all(&dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

/// Unpack a `.tar.zst` of plain files and directories into `dest`.
fn unpack(archive: &Path, dest: &Path) -> Result<()> {
    let reader = io::BufReader::new(File::open(archive)?);
    let decoder = ruzstd::decoding::StreamingDecoder::new(reader)
        .map_err(|e| Error(format!("cannot decompress the archive: {e}")))?;
    fs::create_dir(dest)?;
    let mut dirs = vec![dest.to_owned()];
    for entry in tar::Archive::new(decoder).entries()? {
        let mut entry = entry?;
        let rel = entry.path()?.into_owned();
        let plain = rel
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
        if !plain {
            return err(format!("unsafe path in the archive: {}", rel.display()));
        }
        let path = dest.join(&rel);
        match entry.header().entry_type() {
            tar::EntryType::Directory => {
                fs::create_dir_all(&path)?;
                dirs.push(path);
            }
            tar::EntryType::Regular => {
                let executable = entry.header().mode()? & 0o100 != 0;
                let mut file = File::create_new(&path)?;
                io::copy(&mut entry, &mut file)?;
                let mode = if executable { 0o755 } else { 0o644 };
                file.set_permissions(fs::Permissions::from_mode(mode))?;
                file.sync_all()?;
            }
            other => return err(format!("unexpected {other:?} entry in the archive")),
        }
    }
    for dir in dirs {
        sync_dir(&dir)?;
    }
    Ok(())
}

/// Install a checked archive as `build` and make it the one that starts next.
/// `running` becomes `previous`: it got far enough to run the updater.
pub fn install_archive(
    install: &Install,
    archive: &Path,
    build: &str,
    running: &str,
) -> Result<()> {
    let unpacked = work_dir(install).join("unpacked");
    unpack(archive, &unpacked)?;
    let game = unpacked.join(GAME_BIN);
    let runnable = fs::metadata(&game)
        .map(|m| m.is_file() && m.permissions().mode() & 0o100 != 0)
        .unwrap_or(false);
    if !runnable {
        return err("the archive has no game in it");
    }

    let versions = install.home.join("versions");
    let target = install.version_dir(build);
    if target.exists() {
        // Left by an update that was cut off just before the switch.
        if build == running || install.link("current").as_deref() == Some(build) {
            return err(format!("build {build} is already in use"));
        }
        fs::remove_dir_all(&target)?;
    }
    fs::rename(&unpacked, &target)?;
    sync_dir(&versions)?;

    install.set_link("previous", running)?;
    install.set_link("current", build)?;
    sync_dir(&install.home)?;

    // The switch is done; tidying up may fail without harm.
    let _ = fs::remove_dir_all(work_dir(install));
    for entry in fs::read_dir(&versions).into_iter().flatten().flatten() {
        let name = entry.file_name();
        if name != build && name != running {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(())
}
