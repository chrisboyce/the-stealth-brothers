//! Who this device is and whom it may play with (PLAN.md section 5). Both
//! files are written by `nix run .#provision` and never change afterwards:
//!
//! ```text
//! <home>/identity.key   this device's private key, 64 hex digits
//! <home>/peers.toml     this player's name, and the names and IDs of the others
//! ```

use iroh::{EndpointId, SecretKey};
use serde::Deserialize;
use std::path::Path;
use tsb_updater::hex;

pub const KEY_FILE: &str = "identity.key";
pub const PEERS_FILE: &str = "peers.toml";

#[derive(Clone, Debug)]
pub struct Peer {
    pub name: String,
    pub id: EndpointId,
}

#[derive(Clone)]
pub struct Identity {
    pub name: String,
    pub key: SecretKey,
    pub peers: Vec<Peer>,
}

#[derive(Deserialize)]
struct PeersFile {
    name: String,
    #[serde(default)]
    peer: Vec<PeerEntry>,
}

#[derive(Deserialize)]
struct PeerEntry {
    name: String,
    id: String,
}

impl Identity {
    /// `None` when the device has not been provisioned. Errors never repeat
    /// what the files say.
    pub fn load(dir: &Path) -> Result<Option<Self>, String> {
        let key_path = dir.join(KEY_FILE);
        if !key_path.exists() {
            return Ok(None);
        }
        let read = |path: &Path| {
            std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
        };
        let key = hex::decode(read(&key_path)?.trim())
            .ok_or_else(|| format!("{} is not a key", key_path.display()))?;
        Self::new(SecretKey::from_bytes(&key), &read(&dir.join(PEERS_FILE))?).map(Some)
    }

    fn new(key: SecretKey, peers: &str) -> Result<Self, String> {
        let file: PeersFile =
            toml::from_str(peers).map_err(|e| format!("{PEERS_FILE}: {}", e.message()))?;
        let mut peers: Vec<Peer> = Vec::new();
        for entry in file.peer {
            let id: EndpointId = entry
                .id
                .parse()
                .map_err(|_| format!("{PEERS_FILE}: the ID of {} is not valid", entry.name))?;
            if id == key.public() || peers.iter().any(|p| p.id == id) {
                return Err(format!("{PEERS_FILE}: the ID of {} is not new", entry.name));
            }
            peers.push(Peer {
                name: entry.name,
                id,
            });
        }
        Ok(Self {
            name: file.name,
            key,
            peers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> SecretKey {
        SecretKey::from_bytes(&[n; 32])
    }

    #[test]
    fn reads_names_and_ids() {
        let text = format!(
            "name = \"Ann\"\n[[peer]]\nname = \"Bob\"\nid = \"{}\"\n",
            key(2).public()
        );
        let identity = Identity::new(key(1), &text).unwrap();
        assert_eq!(identity.name, "Ann");
        assert_eq!(identity.peers[0].name, "Bob");
        assert_eq!(identity.peers[0].id, key(2).public());
        // The same file on Bob's own device would be a copied key.
        assert!(Identity::new(key(2), &text).is_err());
    }

    /// `xtask provision` works the ID out without iroh; both must agree.
    #[test]
    fn ids_are_plain_ed25519_public_keys() {
        let seed = [7; 32];
        let public = tsb_updater::SigningKey::from_bytes(&seed).verifying_key();
        assert_eq!(
            hex::encode(public.as_bytes()),
            SecretKey::from_bytes(&seed).public().to_string()
        );
    }
}
