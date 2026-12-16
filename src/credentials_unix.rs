//! Secret Service on Linux; Keychain on macOS. No plaintext fallback.
use keyring::{Entry, Error};

fn entry(endpoint: &str) -> Result<Entry, String> {
    Entry::new("git-rustle:api", endpoint).map_err(|e| e.to_string())
}

pub fn read(endpoint: &str) -> Result<Option<String>, String> {
    match entry(endpoint)?.get_password() {
        Ok(token) => Ok(Some(token)),
        Err(Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Cannot read API token: {e}")),
    }
}

pub fn write(endpoint: &str, token: &str) -> Result<(), String> {
    if token.is_empty() || token.len() > 2560 || token.chars().any(char::is_control) {
        return Err("Token must contain 1–2560 bytes without control characters".into());
    }
    entry(endpoint)?
        .set_password(token)
        .map_err(|e| format!("Cannot save API token: {e}"))
}

pub fn delete(endpoint: &str) -> Result<(), String> {
    match entry(endpoint)?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("Cannot remove API token: {e}")),
    }
}

// Only Windows shipped with legacy project-scoped Credential Manager entries.
pub fn legacy_shared(_: &str, _: &str) -> Result<Option<String>, String> {
    Ok(None)
}

pub fn delete_legacy(_: &str, _: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
pub(crate) fn write_fixture(endpoint: &str, token: &str) -> bool {
    match write(endpoint, token) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("Credential fixture unavailable: {e}");
            false
        }
    }
}
