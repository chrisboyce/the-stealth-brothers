//! The signed description of a release.

use crate::{Result, err, hex};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub build: u32,
    pub version: String,
    pub protocol: u32,
    /// Source revision the build came from.
    pub revision: String,
    /// File name of the archive, next to the manifest.
    pub archive: String,
    pub size: u64,
    pub sha256: String,
}

impl Manifest {
    /// The manifest file and its detached signature file.
    pub fn sign(&self, key: &SigningKey) -> (Vec<u8>, String) {
        let bytes = serde_json::to_vec_pretty(self).expect("a manifest is plain data");
        let signature = hex::encode(&key.sign(&bytes).to_bytes());
        (bytes, signature)
    }

    /// Check the signature first, and only then look at the contents.
    pub fn verify(bytes: &[u8], signature: &str, key: &VerifyingKey) -> Result<Self> {
        let Some(sig) = hex::decode::<64>(signature.trim()) else {
            return err("the manifest signature is malformed");
        };
        if key
            .verify_strict(bytes, &Signature::from_bytes(&sig))
            .is_err()
        {
            return err("the manifest signature does not match");
        }
        let m: Self = match serde_json::from_slice(bytes) {
            Ok(m) => m,
            Err(e) => return err(format!("cannot read the manifest: {e}")),
        };
        let plain_name = !m.archive.starts_with('.')
            && !m.archive.is_empty()
            && m.archive
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
        if !plain_name {
            return err("the archive name in the manifest is not a plain file name");
        }
        if hex::decode::<32>(&m.sha256).is_none() {
            return err("the archive hash in the manifest is malformed");
        }
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest {
            build: 2,
            version: "0.1.0".into(),
            protocol: 1,
            revision: "abc".into(),
            archive: "tsb-2.tar.zst".into(),
            size: 3,
            sha256: "00".repeat(32),
        }
    }

    #[test]
    fn accepts_its_own_signature_only() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let other = SigningKey::from_bytes(&[8; 32]);
        let (bytes, sig) = manifest().sign(&key);
        assert_eq!(
            Manifest::verify(&bytes, &sig, &key.verifying_key()).unwrap(),
            manifest()
        );
        assert!(Manifest::verify(&bytes, &sig, &other.verifying_key()).is_err());
        assert!(Manifest::verify(&bytes, "", &key.verifying_key()).is_err());
        for i in 0..bytes.len() {
            let mut altered = bytes.clone();
            altered[i] ^= 1;
            assert!(Manifest::verify(&altered, &sig, &key.verifying_key()).is_err());
        }
    }

    #[test]
    fn rejects_archive_paths_even_when_signed() {
        let key = SigningKey::from_bytes(&[7; 32]);
        for name in ["../x", "/etc/x", "a/b", "", ".hidden", "a?b"] {
            let m = Manifest {
                archive: name.into(),
                ..manifest()
            };
            let (bytes, sig) = m.sign(&key);
            assert!(Manifest::verify(&bytes, &sig, &key.verifying_key()).is_err());
        }
    }
}
