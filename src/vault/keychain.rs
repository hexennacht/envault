use std::collections::HashMap;
use std::sync::{LazyLock, Once, RwLock};

use keyring::Entry;

pub const SERVICE_NAME: &str = "envault";

static FALLBACK_KEYCHAIN: LazyLock<RwLock<HashMap<String, [u8; 32]>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

static KEYRING_WARN_ONCE: Once = Once::new();

fn os_keyring_disabled() -> bool {
    cfg!(test)
        || std::env::var("ENVAULT_NO_KEYCHAIN")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
}

fn warn_keyring_unavailable(err: &keyring::Error) {
    KEYRING_WARN_ONCE.call_once(|| {
        eprintln!(
            "warning: OS keychain unavailable ({err}); session keys will not persist across runs"
        );
    });
}

/// Derive a vault-salt-scoped keychain account name so two vaults with the same project name
/// never share a cached key.
pub fn salt_scoped_account(project: &str, salt: &[u8]) -> String {
    let prefix: String = salt.iter().take(8).map(|b| format!("{b:02x}")).collect();
    format!("{project}:{prefix}")
}

/// Store derived encryption key for a project (or salt-scoped account) in the OS keychain
/// with an in-memory fallback cache.
pub fn store_key(project: &str, key: &[u8; 32]) -> anyhow::Result<()> {
    store_key_for_account(project, key)
}

/// Store derived encryption key under an explicit keychain account name.
pub fn store_key_for_account(account: &str, key: &[u8; 32]) -> anyhow::Result<()> {
    if let Ok(mut store) = FALLBACK_KEYCHAIN.write() {
        store.insert(account.to_string(), *key);
    }

    if !os_keyring_disabled()
        && let Ok(entry) = Entry::new(SERVICE_NAME, account)
        && let Err(err) = entry.set_secret(key)
    {
        warn_keyring_unavailable(&err);
    }

    Ok(())
}

/// Load derived encryption key for a project from OS keychain, environment variable, or fallback cache.
pub fn load_key(project: &str) -> anyhow::Result<Option<[u8; 32]>> {
    load_key_for_account(project, project)
}

/// Load derived encryption key using an explicit keychain account name while still honoring
/// `ENVAULT_KEY_<PROJECT>` / `ENVAULT_KEY` environment variable overrides.
pub fn load_key_for_account(
    account: &str,
    project_for_env: &str,
) -> anyhow::Result<Option<[u8; 32]>> {
    // 1. Check in-memory fallback cache
    let in_memory = FALLBACK_KEYCHAIN
        .read()
        .ok()
        .and_then(|store| store.get(account).copied());
    if let Some(key) = in_memory {
        return Ok(Some(key));
    }

    // 2. Check environment variable fallback (e.g. ENVAULT_KEY_<PROJECT> or ENVAULT_KEY)
    let env_var_name = format!("ENVAULT_KEY_{}", sanitize_env_name(project_for_env));
    let env_key = std::env::var(&env_var_name)
        .ok()
        .or_else(|| std::env::var("ENVAULT_KEY").ok())
        .and_then(|v| parse_hex_key(&v));

    if let Some(key) = env_key {
        if let Ok(mut store) = FALLBACK_KEYCHAIN.write() {
            store.insert(account.to_string(), key);
        }
        return Ok(Some(key));
    }

    // 3. Check OS keyring
    if !os_keyring_disabled()
        && let Ok(entry) = Entry::new(SERVICE_NAME, account)
    {
        match entry.get_secret() {
            Ok(bytes) => {
                let resolved_key = if bytes.len() == 32 {
                    let mut key = [0u8; 32];
                    key.copy_from_slice(&bytes);
                    Some(key)
                } else if bytes.len() == 64 {
                    std::str::from_utf8(&bytes).ok().and_then(parse_hex_key)
                } else {
                    None
                };

                if let Some(key) = resolved_key {
                    if let Ok(mut store) = FALLBACK_KEYCHAIN.write() {
                        store.insert(account.to_string(), key);
                    }
                    return Ok(Some(key));
                }
            }
            Err(keyring::Error::NoEntry) => {
                // Not found in keyring
            }
            Err(err) => {
                warn_keyring_unavailable(&err);
            }
        }
    }

    Ok(None)
}

/// Delete cached key from OS keychain and fallback cache for a given project.
pub fn delete_key(project: &str) -> anyhow::Result<()> {
    delete_key_for_account(project)
}

/// Delete cached key from OS keychain and fallback cache for an explicit account name.
pub fn delete_key_for_account(account: &str) -> anyhow::Result<()> {
    if let Ok(mut store) = FALLBACK_KEYCHAIN.write() {
        store.remove(account);
    }

    if !os_keyring_disabled()
        && let Ok(entry) = Entry::new(SERVICE_NAME, account)
    {
        let _ = entry.delete_credential();
    }

    Ok(())
}

/// Clear in-memory fallback cache (useful in tests).
pub fn clear_fallback_keychain() {
    if let Ok(mut store) = FALLBACK_KEYCHAIN.write() {
        store.clear();
    }
}

fn sanitize_env_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect()
}

fn parse_hex_key(hex_str: &str) -> Option<[u8; 32]> {
    let s = hex_str.trim();
    if s.len() != 64 {
        return None;
    }
    let (chunks, _) = s.as_bytes().as_chunks::<2>();
    let mut key = [0u8; 32];
    for (i, chunk) in chunks.iter().enumerate() {
        let chunk_str = std::str::from_utf8(chunk).ok()?;
        key[i] = u8::from_str_radix(chunk_str, 16).ok()?;
    }
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_store_and_load_fallback_keychain() {
        let proj = "test-proj-fallback";
        let key = [0xabu8; 32];

        let _ = delete_key(proj);

        store_key(proj, &key).expect("store_key should succeed");
        let loaded = load_key(proj).expect("load_key should succeed");
        assert_eq!(loaded, Some(key));

        delete_key(proj).expect("delete_key should succeed");
        let after_delete = load_key(proj).expect("load_key should succeed");
        assert_eq!(after_delete, None);
    }

    #[test]
    fn test_salt_scoped_account_distinct_across_salts() {
        let salt_a = [0x11u8; 32];
        let salt_b = [0x22u8; 32];
        let acct_a = salt_scoped_account("my-app", &salt_a);
        let acct_b = salt_scoped_account("my-app", &salt_b);
        assert_ne!(acct_a, acct_b);
        assert!(acct_a.starts_with("my-app:"));
    }

    #[test]
    fn test_env_var_fallback() {
        let proj = "test-env-proj";
        let key = [0x55u8; 32];
        let hex_str: String = key.iter().map(|b| format!("{b:02x}")).collect();

        clear_fallback_keychain();

        let env_var = "ENVAULT_KEY_TEST_ENV_PROJ";
        unsafe {
            std::env::set_var(env_var, &hex_str);
        }

        let loaded = load_key(proj).expect("load_key with env var should succeed");
        assert_eq!(loaded, Some(key));

        unsafe {
            std::env::remove_var(env_var);
        }
        clear_fallback_keychain();
    }

    #[test]
    fn test_parse_hex_key() {
        let raw = [42u8; 32];
        let hex_str: String = raw.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(parse_hex_key(&hex_str), Some(raw));

        assert_eq!(parse_hex_key("abcd"), None);
        assert_eq!(parse_hex_key(&"z".repeat(64)), None);
    }
}
