use crate::{Error, Result};
use keyring::Entry;
use zeroize::Zeroizing;

/// Credential service name shared with the opt-in system store cleanup guard.
pub const SERVICE: &str = "cross-harness-memory-manager.vault";

/// The key and any binary secret returned by the backend are wiped on drop.
pub struct DataKey(Zeroizing<[u8; 32]>);

impl DataKey {
    pub fn new(bytes: [u8; 32]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub(crate) fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

pub trait KeyProvider {
    fn unlock(&self, key_id: &str) -> Result<DataKey>;
}

pub struct SystemKeys;

pub(crate) fn validate_key_id(key_id: &str) -> Result<()> {
    if key_id.len() != 32
        || !key_id
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(Error::InvalidInput);
    }
    Ok(())
}

fn key_error(error: keyring::Error) -> Error {
    match error {
        keyring::Error::NoStorageAccess(_) => Error::KeyLocked,
        _ => Error::KeyUnavailable,
    }
}

impl SystemKeys {
    /// Explicit initialization only. A missing key during recovery must stay missing.
    pub fn provision(&self) -> Result<String> {
        let mut id = [0; 16];
        getrandom::fill(&mut id).map_err(|_| Error::RandomUnavailable)?;
        let key_id = format!("{:032x}", u128::from_be_bytes(id));
        let entry = Entry::new(SERVICE, &key_id).map_err(key_error)?;
        // set_secret also updates existing entries. Fail closed on an ID collision.
        match entry.get_secret() {
            Err(keyring::Error::NoEntry) => {}
            Err(error) => return Err(key_error(error)),
            Ok(existing) => {
                drop(Zeroizing::new(existing));
                return Err(Error::KeyUnavailable);
            }
        }
        let mut secret = Zeroizing::new([0; 32]);
        getrandom::fill(secret.as_mut()).map_err(|_| Error::RandomUnavailable)?;
        entry.set_secret(secret.as_ref()).map_err(key_error)?;
        Ok(key_id)
    }
}

impl KeyProvider for SystemKeys {
    fn unlock(&self, key_id: &str) -> Result<DataKey> {
        validate_key_id(key_id)?;
        let entry = Entry::new(SERVICE, key_id).map_err(key_error)?;
        let secret = Zeroizing::new(entry.get_secret().map_err(key_error)?);
        let mut key = DataKey::new([0; 32]);
        if secret.len() != key.bytes().len() {
            return Err(Error::KeyUnavailable);
        }
        key.0.copy_from_slice(&secret);
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_ids_require_exactly_32_lowercase_hex_digits() {
        validate_key_id("0123456789abcdef0123456789abcdef").unwrap();
        for value in [
            "",
            "1234",
            "0123456789abcdef0123456789abcdeF",
            "0123456789abcdef0123456789abcde/",
            "0123456789abcdef0123456789abcdef0",
        ] {
            assert!(matches!(validate_key_id(value), Err(Error::InvalidInput)));
        }
    }

    #[test]
    fn locked_and_missing_keys_have_distinct_errors() {
        let denied = keyring::Error::NoStorageAccess(std::io::Error::other("test").into());
        assert!(matches!(key_error(denied), Error::KeyLocked));
        assert!(matches!(
            key_error(keyring::Error::NoEntry),
            Error::KeyUnavailable
        ));
    }
}
