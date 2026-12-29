//! Immutable, local snapshots. Only a BodyRef may cross into an event or queue.
use crate::{
    Error, Result,
    keys::{KeyProvider, validate_key_id},
    model::{Harness, SnapshotEvidence, SnapshotInput, SourceId},
};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

const FORMAT: &[u8; 4] = b"CHM\x01";
const KEY_LEN: usize = 32; // Lowercase hex key identifier, never key material.
const HEADER: usize = FORMAT.len() + KEY_LEN + 24;

#[derive(Debug, PartialEq, Eq, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrdinaryRef {
    blob_ref: String,
    plaintext_hash: String,
}

#[derive(Debug, PartialEq, Eq, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SealedRef {
    blob_ref: String,
    ciphertext_hash: String,
}

#[derive(Debug, PartialEq, Eq, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BodyRef {
    Ordinary(OrdinaryRef),
    Sensitive(SealedRef),
}

impl BodyRef {
    pub fn blob_ref(&self) -> &str {
        match self {
            Self::Ordinary(r) => &r.blob_ref,
            Self::Sensitive(r) => &r.blob_ref,
        }
    }

    /// Content eligibility only. The caller must also enforce project permissions.
    pub fn indexable(&self) -> Option<&OrdinaryRef> {
        match self {
            Self::Ordinary(r) => Some(r),
            Self::Sensitive(_) => None,
        }
    }

    fn validated_name(&self) -> Result<&str> {
        let prefix = if self.indexable().is_some() {
            "plain-"
        } else {
            "sealed-"
        };
        let name = self.blob_ref();
        let id = name.strip_prefix(prefix).ok_or(Error::InvalidInput)?;
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::InvalidInput);
        }
        Ok(name)
    }
}

// This private wire type is never logged or returned. Titles are retained in
// the original Markdown. No separate plaintext title index is written here.
#[derive(Serialize, Deserialize)]
struct Stored {
    source_id: SourceId,
    evidence: SnapshotEvidence,
    body: String,
    fingerprint: [u8; 32],
}

pub(crate) fn requires_sealing(input: &SnapshotInput) -> bool {
    // A root label alone cannot establish project ownership of Codex output.
    if input.must_seal || input.evidence.harness == Harness::Codex {
        return true;
    }
    let path = input.evidence.relative_path.to_string_lossy();
    let markers = [
        "sensitive",
        "secret",
        "password",
        "apikey",
        "token",
        "authorization:",
        "privatekey",
        "bearer ",
        "sk-",
        "ghp_",
        "github_pat_",
        ".env",
    ];
    [path.as_bytes(), input.bytes.as_slice()]
        .iter()
        .any(|value| {
            let normalized = Zeroizing::new(
                value
                    .iter()
                    .copied()
                    .filter(|b| !b.is_ascii_whitespace() && !matches!(b, b'_' | b'-'))
                    .collect::<Vec<_>>(),
            );
            markers.iter().any(|marker| {
                let text = if marker.contains(['_', '-', ' ']) {
                    *value
                } else {
                    normalized.as_slice()
                };
                text.windows(marker.len())
                    .any(|s| s.eq_ignore_ascii_case(marker.as_bytes()))
            })
        })
}

fn snapshot_error(err: std::io::Error) -> Error {
    if err.kind() == std::io::ErrorKind::NotFound {
        Error::SnapshotMissing
    } else {
        Error::Io(err.kind().into())
    }
}

pub struct Vault<K> {
    dir: PathBuf,
    key_id: Option<String>,
    keys: K,
}

impl<K: KeyProvider> Vault<K> {
    pub fn new(dir: &Path, key_id: &str, keys: K) -> Result<Self> {
        validate_key_id(key_id)?;
        Ok(Self {
            dir: dir.to_owned(),
            key_id: Some(key_id.into()),
            keys,
        })
    }

    /// An unconfigured CLI can work with ordinary memories without touching
    /// the system keychain. Encrypted writes require explicit provisioning.
    pub fn unconfigured(dir: PathBuf, keys: K) -> Self {
        Self {
            dir,
            key_id: None,
            keys,
        }
    }

    pub fn put(&self, input: SnapshotInput) -> Result<BodyRef> {
        let sensitive = requires_sealing(&input);
        self.store(input, sensitive)
    }

    /// Use for explicit user classifications and for derived content with a
    /// sensitive ancestor. There is intentionally no force-plaintext option.
    pub fn put_sensitive(&self, input: SnapshotInput) -> Result<BodyRef> {
        self.store(input, true)
    }

    fn store(&self, input: SnapshotInput, sensitive: bool) -> Result<BodyRef> {
        input.validate_capture()?;
        let body = String::from_utf8(input.bytes).map_err(|_| Error::InvalidInput)?;
        let record = Stored {
            source_id: input.source_id,
            evidence: input.evidence,
            body,
            fingerprint: input.fingerprint,
        };
        let encoded = Zeroizing::new(serde_json::to_vec(&record).map_err(|_| Error::InvalidInput)?);
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|_| Error::RandomUnavailable)?;
        let id = format!("{:032x}", u128::from_be_bytes(random));
        if sensitive {
            let name = format!("sealed-{id}");
            let key_id = self.key_id.as_deref().ok_or(Error::KeyUnavailable)?;
            let key = self.keys.unlock(key_id)?;
            let cipher = XChaCha20Poly1305::new(key.bytes().into());
            let mut nonce = [0u8; 24];
            getrandom::fill(&mut nonce).map_err(|_| Error::RandomUnavailable)?;
            let mut envelope = [FORMAT.as_slice(), key_id.as_bytes(), &nonce].concat();
            let aad = [name.as_bytes(), &envelope].concat();
            let encrypted = cipher
                .encrypt(
                    XNonce::from_slice(&nonce),
                    Payload {
                        msg: &encoded,
                        aad: &aad,
                    },
                )
                .map_err(|_| Error::AuthenticationFailed)?;
            envelope.extend_from_slice(&encrypted);
            self.publish(&name, &envelope)?;
            Ok(BodyRef::Sensitive(SealedRef {
                blob_ref: name,
                ciphertext_hash: format!("{:x}", Sha256::digest(&envelope)),
            }))
        } else {
            let name = format!("plain-{id}");
            self.publish(&name, &encoded)?;
            Ok(BodyRef::Ordinary(OrdinaryRef {
                blob_ref: name,
                plaintext_hash: format!("{:x}", Sha256::digest(&encoded)),
            }))
        }
    }

    fn publish(&self, name: &str, bytes: &[u8]) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut file = NamedTempFile::new_in(&self.dir)?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        let published = file
            .persist_noclobber(self.dir.join(name))
            .map_err(|e| e.error)?;
        published.sync_all()?;
        #[cfg(unix)]
        fs::File::open(&self.dir)?.sync_all()?;
        Ok(())
    }

    pub fn get(&self, reference: &BodyRef) -> Result<Vec<u8>> {
        Ok(self.snapshot(reference)?.bytes)
    }

    pub fn snapshot(&self, reference: &BodyRef) -> Result<SnapshotInput> {
        let name = reference.validated_name()?;
        let dir = cap_std::fs::Dir::open_ambient_dir(&self.dir, cap_std::ambient_authority())
            .map_err(snapshot_error)?;
        let meta = dir.symlink_metadata(name).map_err(snapshot_error)?;
        if !meta.is_file() {
            return Err(Error::UnsafePath);
        }
        let raw = dir.read(name).map_err(snapshot_error)?;
        let hash = format!("{:x}", Sha256::digest(&raw));
        let encoded = Zeroizing::new(match reference {
            BodyRef::Ordinary(r) if r.plaintext_hash == hash => raw,
            BodyRef::Sensitive(r)
                if r.ciphertext_hash == hash
                    && raw.starts_with(FORMAT)
                    && raw.len() >= HEADER + 16 =>
            {
                let key_end = FORMAT.len() + KEY_LEN;
                let id = std::str::from_utf8(&raw[FORMAT.len()..key_end])
                    .map_err(|_| Error::AuthenticationFailed)?;
                validate_key_id(id).map_err(|_| Error::AuthenticationFailed)?;
                if self.key_id.is_none() {
                    return Err(Error::KeyUnavailable);
                }
                let key = self.keys.unlock(id)?;
                let cipher = XChaCha20Poly1305::new(key.bytes().into());
                let aad = [name.as_bytes(), &raw[..HEADER]].concat();
                cipher
                    .decrypt(
                        XNonce::from_slice(&raw[key_end..HEADER]),
                        Payload {
                            msg: &raw[HEADER..],
                            aad: &aad,
                        },
                    )
                    .map_err(|_| Error::AuthenticationFailed)?
            }
            _ => return Err(Error::AuthenticationFailed),
        });
        let record: Stored =
            serde_json::from_slice(&encoded).map_err(|_| Error::AuthenticationFailed)?;
        let snapshot = SnapshotInput::capture(
            record.source_id,
            record.evidence,
            record.body.into_bytes(),
            matches!(reference, BodyRef::Sensitive(_)),
        )?;
        if record.fingerprint != snapshot.fingerprint {
            return Err(Error::AuthenticationFailed);
        }
        Ok(snapshot)
    }
}
