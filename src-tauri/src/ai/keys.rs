//! API keys in the OS keyring, one account per provider.
use super::AiError;

const SERVICE: &str = "job-tracker";

fn entry(account: &str) -> Result<keyring::Entry, AiError> {
    keyring::Entry::new(SERVICE, account).map_err(|e| AiError::Keyring(e.to_string()))
}

pub fn load(account: &str) -> Result<Option<String>, AiError> {
    match entry(account)?.get_password() {
        Ok(k) if !k.trim().is_empty() => Ok(Some(k)),
        // No entry, or no usable keyring on this machine: carry on without a saved key.
        Ok(_) | Err(keyring::Error::NoEntry) | Err(keyring::Error::NoStorageAccess(_)) | Err(keyring::Error::PlatformFailure(_)) => Ok(None),
        Err(e) => Err(AiError::Keyring(e.to_string())),
    }
}

pub fn save(account: &str, key: &str) -> Result<(), AiError> {
    entry(account)?.set_password(key.trim()).map_err(|e| AiError::Keyring(e.to_string()))
}

pub fn clear(account: &str) -> Result<(), AiError> {
    match entry(account)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(AiError::Keyring(e.to_string())),
    }
}
