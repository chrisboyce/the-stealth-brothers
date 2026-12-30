//! Give every device its own identity (PLAN.md section 5). Each device has a
//! folder in `~/.config/tsb/provision/`, never inside a repo:
//!
//! ```text
//! <folder>/device.toml    the player's name, and the SSH name if there is one
//! <folder>/identity.key   made once and never replaced
//! <folder>/peers.toml     everyone else; written again whenever devices change
//! ```

use crate::{Result, option};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tsb_updater::{SigningKey, hex};

const DEVICE: &str = "device.toml";
const KEY: &str = "identity.key";
const PEERS: &str = "peers.toml";

struct Device {
    folder: String,
    name: String,
    ssh: Option<String>,
    id: String,
}

pub fn run(args: &[String]) -> Result<()> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    let root = PathBuf::from(home).join(".config/tsb/provision");
    match args.first().map(String::as_str) {
        Some("add") => {
            let folder = args.get(1).ok_or("which folder?")?;
            let name = option(args, "--name").ok_or("missing --name")?;
            add(&root, folder, name, option(args, "--ssh"))?;
            write_peers(&root)
        }
        Some("install") => install(&root, &args[1..]),
        None => write_peers(&root),
        Some(other) => Err(format!("unknown: provision {other}").into()),
    }
}

fn refuse_repo(dir: &Path) -> Result<()> {
    let real = dir.canonicalize()?;
    if real
        .ancestors()
        .any(|d| d.join(".jj").exists() || d.join(".git").exists())
    {
        return Err("refusing to write keys inside a repo".into());
    }
    Ok(())
}

fn add(root: &Path, folder: &str, name: &str, ssh: Option<&str>) -> Result<()> {
    if folder.is_empty()
        || !folder
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("a folder name has only letters, digits and dashes".into());
    }
    let dir = root.join(folder);
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    refuse_repo(&dir)?;
    let mut table = toml::Table::new();
    table.insert("name".into(), name.into());
    if let Some(ssh) = ssh {
        table.insert("ssh".into(), ssh.into());
    }
    fs::write(dir.join(DEVICE), table.to_string())?;
    let key = dir.join(KEY);
    if key.exists() {
        println!("{folder}: keeps its key");
        return Ok(());
    }
    let mut seed = [0; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut seed)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&key)?;
    writeln!(file, "{}", hex::encode(&seed))?;
    file.sync_all()?;
    println!("{folder}: new key");
    Ok(())
}

fn devices(root: &Path) -> Result<Vec<Device>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(root).map_err(|_| "no devices yet; use: provision add")? {
        let dir = entry?.path();
        let Ok(text) = fs::read_to_string(dir.join(DEVICE)) else {
            continue;
        };
        let folder = dir.file_name().unwrap().to_string_lossy().into_owned();
        let table: toml::Table = text.parse()?;
        let get = |k: &str| table.get(k).and_then(|v| v.as_str()).map(str::to_owned);
        let seed = hex::decode(fs::read_to_string(dir.join(KEY))?.trim())
            .ok_or_else(|| format!("{folder}: {KEY} is not a key"))?;
        found.push(Device {
            name: get("name").ok_or_else(|| format!("{folder}: no name"))?,
            ssh: get("ssh"),
            id: hex::encode(SigningKey::from_bytes(&seed).verifying_key().as_bytes()),
            folder,
        });
    }
    found.sort_by(|a, b| a.folder.cmp(&b.folder));
    for (i, d) in found.iter().enumerate() {
        if found[..i].iter().any(|e| e.id == d.id) {
            return Err(format!("{} has a copy of another device's key", d.folder).into());
        }
    }
    Ok(found)
}

fn peers_file(me: &Device, all: &[Device]) -> String {
    let mut table = toml::Table::new();
    table.insert("name".into(), me.name.clone().into());
    let peers: Vec<toml::Value> = all
        .iter()
        .filter(|d| d.id != me.id)
        .map(|d| {
            let mut peer = toml::Table::new();
            peer.insert("name".into(), d.name.clone().into());
            peer.insert("id".into(), d.id.clone().into());
            peer.into()
        })
        .collect();
    table.insert("peer".into(), peers.into());
    table.to_string()
}

fn write_peers(root: &Path) -> Result<()> {
    let all = devices(root)?;
    refuse_repo(root)?;
    for me in &all {
        fs::write(root.join(&me.folder).join(PEERS), peers_file(me, &all))?;
        println!(
            "{}: \"{}\" knows {} others",
            me.folder,
            me.name,
            all.len() - 1
        );
    }
    println!("in {}", root.display());
    Ok(())
}

/// Copy the files to the devices that have an SSH name: all, or those named.
fn install(root: &Path, only: &[String]) -> Result<()> {
    write_peers(root)?;
    let all = devices(root)?;
    if let Some(unknown) = only.iter().find(|o| !all.iter().any(|d| d.folder == **o)) {
        return Err(format!("no device called {unknown}").into());
    }
    let mut failed = false;
    for d in all
        .iter()
        .filter(|d| only.is_empty() || only.contains(&d.folder))
    {
        let Some(ssh) = &d.ssh else { continue };
        let dir = root.join(&d.folder);
        // Never replaces another key: the others know this device by it.
        let done = send(
            ssh,
            &dir.join(KEY),
            "set -e; umask 077; cd .local/share/tsb; cat > identity.key.new
             if [ -e identity.key ] && ! cmp -s identity.key identity.key.new; then
               rm identity.key.new; echo 'this device already has another key' >&2; exit 1
             fi
             mv identity.key.new identity.key",
        )
        .and_then(|()| {
            send(
                ssh,
                &dir.join(PEERS),
                "set -e; umask 077; cd .local/share/tsb; cat > peers.toml.new; mv peers.toml.new peers.toml",
            )
        });
        match done {
            Ok(()) => println!("{}: installed", d.folder),
            Err(e) => {
                failed = true;
                println!("{}: NOT installed: {e}", d.folder);
            }
        }
    }
    if failed {
        return Err("not every device was reached".into());
    }
    Ok(())
}

/// Run a script on the device with a file as its input.
fn send(ssh: &str, file: &Path, script: &str) -> Result<()> {
    let status = Command::new("ssh")
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=10",
            ssh,
            script,
        ])
        .stdin(Stdio::from(fs::File::open(file)?))
        .status()?;
    if !status.success() {
        return Err("ssh failed (is it asleep?)".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tsb-provision-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn everyone_gets_a_key_and_the_ids_of_the_others() {
        let root = temp("three");
        for name in ["ann", "bob", "cat"] {
            add(&root, name, name, None).unwrap();
        }
        write_peers(&root).unwrap();
        let key = fs::read(root.join("ann").join(KEY)).unwrap();
        let peers = fs::read_to_string(root.join("ann").join(PEERS)).unwrap();
        let all = devices(&root).unwrap();
        assert!(!peers.contains(&all[0].id));
        assert!(peers.contains(&all[1].id) && peers.contains(&all[2].id));

        // Again, with a new name: the key stays.
        add(&root, "ann", "Anna", None).unwrap();
        assert_eq!(fs::read(root.join("ann").join(KEY)).unwrap(), key);

        // A copied key is noticed.
        fs::write(root.join("bob").join(KEY), &key).unwrap();
        assert!(write_peers(&root).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn refuses_to_write_inside_a_repo() {
        let root = temp("repo");
        fs::create_dir_all(root.join(".jj")).unwrap();
        assert!(add(&root.join("inside"), "ann", "Ann", None).is_err());
        assert!(!root.join("inside/ann").join(KEY).exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
