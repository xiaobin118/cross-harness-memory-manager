//! Explicit pipe input for a caller-managed, uniformly random data key.
//! The state marker identifies the provider so an omitted flag can never
//! trigger a lookup for a pipe key in the operating system's credential store.
use chm::{
    Error, Result,
    keys::{DataKey, KeyProvider, SystemKeys},
    vault::Vault,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, ErrorKind, IsTerminal, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

const PREFIX: &str = "stdin-v1:";

enum Keys {
    System,
    Pipe {
        id: String,
        secret: Zeroizing<[u8; 32]>,
    },
}

impl KeyProvider for Keys {
    fn unlock(&self, key_id: &str) -> Result<DataKey> {
        match self {
            Self::System => SystemKeys.unlock(key_id),
            Self::Pipe { id, secret } if id == key_id => Ok(DataKey::new(**secret)),
            Self::Pipe { .. } => Err(Error::KeyUnavailable),
        }
    }
}

fn read_secret() -> Result<Zeroizing<[u8; 32]>> {
    let mut input = io::stdin().lock();
    if input.is_terminal() {
        return Err(Error::InvalidInput);
    }
    let mut key = Zeroizing::new([0; 32]);
    input
        .read_exact(key.as_mut())
        .map_err(|_| Error::InvalidInput)?;
    let mut extra = Zeroizing::new([0; 1]);
    if input.read(extra.as_mut())? != 0 {
        return Err(Error::InvalidInput);
    }
    Ok(key)
}

// Never silently assign a new key when the marker of an existing sealed
// vault has been lost, or overwrite an ID initialized by another process.
fn initialize(state: &Path, marker: &str) -> Result<()> {
    match fs::read_dir(state.join("vault")) {
        Ok(entries) => {
            for entry in entries {
                if entry?.file_name().to_string_lossy().starts_with("sealed-") {
                    return Err(Error::KeyUnavailable);
                }
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let mut tmp = NamedTempFile::new_in(state)?;
    tmp.write_all(marker.as_bytes())?;
    tmp.as_file().sync_all()?;
    match tmp.persist_noclobber(state.join("key-id")) {
        Ok(published) => {
            published.sync_all()?;
            #[cfg(unix)]
            fs::File::open(state)?.sync_all()?;
            Ok(())
        }
        Err(e) if e.error.kind() == ErrorKind::AlreadyExists => Err(Error::KeyUnavailable),
        Err(e) => Err(e.error.into()),
    }
}

pub fn open_vault(state: &Path, key_stdin: bool) -> Result<Vault<impl KeyProvider>> {
    let dir = state.join("vault");
    let existing = match fs::read_to_string(state.join("key-id")) {
        Ok(id) => Some(id),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if !key_stdin {
        return match existing.as_deref().map(str::trim) {
            Some(id) if id.starts_with(PREFIX) => Err(Error::KeyUnavailable),
            Some(id) => Vault::new(&dir, id, Keys::System),
            None => Ok(Vault::unconfigured(dir, Keys::System)),
        };
    }

    let secret = read_secret()?;
    let hash = Sha256::new()
        .chain_update(b"chm:stdin-key-id:v1\0")
        .chain_update(secret.as_ref())
        .finalize();
    let id = format!("{hash:x}")[..32].to_owned();
    let marker = format!("{PREFIX}{id}");
    match existing {
        Some(value) if value != marker => return Err(Error::KeyUnavailable),
        None => initialize(state, &marker)?,
        Some(_) => {}
    }
    Vault::new(
        &dir,
        &id,
        Keys::Pipe {
            id: id.clone(),
            secret,
        },
    )
}
