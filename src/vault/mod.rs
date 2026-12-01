use std::collections::HashMap;
use std::path::Path;

use anyhow::Context;

pub mod audit;
pub mod crypto;
pub mod db;
pub mod kdf;
pub mod keychain;

// Re-exports of key structs and functions
pub use audit::{AuditAction, AuditEntry, get_audit_log, record_audit, record_audit_at};
pub use crypto::{EncryptedPayload, decrypt, decrypt_payload, encrypt, encrypt_payload};
pub use db::{
    Secret, default_db_path, get_any_secret_blob, get_project_key_check, get_vault_salt, init_db,
    open_db, open_in_memory, set_project_key_check, set_vault_salt,
};
pub use kdf::{derive_key, generate_salt};
pub use keychain::{
    clear_fallback_keychain, delete_key, delete_key_for_account, load_key, load_key_for_account,
    salt_scoped_account, store_key, store_key_for_account,
};

const KEY_CHECK_PLAINTEXT: &str = "envault-key-check-v1";

fn read_salt_32(conn: &rusqlite::Connection) -> anyhow::Result<Option<[u8; 32]>> {
    match db::get_vault_salt(conn)? {
        Some(s) => {
            if s.len() != 32 {
                anyhow::bail!(
                    "invalid salt length in vault_meta: expected 32 bytes, got {}",
                    s.len()
                );
            }
            let mut salt_arr = [0u8; 32];
            salt_arr.copy_from_slice(&s);
            Ok(Some(salt_arr))
        }
        None => Ok(None),
    }
}

/// Verifies `key` for `project` against `project_meta` (or lazily migrates an existing project
/// by decrypting one stored secret). If the project has neither a check blob nor any secrets and
/// `allow_init` is true, creates and persists the check blob.
fn verify_or_init_project_key(
    conn: &rusqlite::Connection,
    project: &str,
    key: &[u8; 32],
    allow_init: bool,
) -> anyhow::Result<bool> {
    if let Some(check_blob) = db::get_project_key_check(conn, project)? {
        return Ok(crypto::decrypt(key, &check_blob)
            .map(|plain| plain == KEY_CHECK_PLAINTEXT)
            .unwrap_or(false));
    }

    if let Some(sample_blob) = db::get_any_secret_blob(conn, project)? {
        if crypto::decrypt(key, &sample_blob).is_ok() {
            let check_blob = crypto::encrypt(key, KEY_CHECK_PLAINTEXT)?;
            db::set_project_key_check(conn, project, &check_blob)?;
            return Ok(true);
        }
        return Ok(false);
    }

    if allow_init {
        let check_blob = crypto::encrypt(key, KEY_CHECK_PLAINTEXT)?;
        db::set_project_key_check(conn, project, &check_blob)?;
        return Ok(true);
    }

    Ok(false)
}

/// Clears any cached keychain entry (salt-scoped and legacy) for `project`.
pub fn lock_project(db_path: &Path, project: &str) -> anyhow::Result<()> {
    keychain::delete_key(project)?;
    if db_path.exists() {
        let conn = db::open_db(db_path)?;
        if let Some(salt) = read_salt_32(&conn)? {
            let account = keychain::salt_scoped_account(project, &salt);
            keychain::delete_key_for_account(&account)?;
        }
    }
    Ok(())
}

/// High-level client for managing encrypted project secrets in a SQLite vault.
pub struct VaultClient {
    conn: rusqlite::Connection,
    project: String,
    scope: String,
    key: [u8; 32],
}

impl std::fmt::Debug for VaultClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultClient")
            .field("project", &self.project)
            .field("scope", &self.scope)
            .field("key", &"[REDACTED]")
            .finish()
    }
}

impl VaultClient {
    /// Open a SQLite database at `db_path`, initialize schemas, ensure master salt exists,
    /// and resolve the 32-byte encryption key from the keychain or by deriving it from `password`.
    /// Key verification runs before caching in the keychain so an invalid password never poisons it.
    pub fn open<'a>(
        db_path: &Path,
        project: &str,
        scope: &str,
        password: impl Into<Option<&'a str>>,
    ) -> anyhow::Result<Self> {
        let conn = db::open_db(db_path)?;

        let salt = match read_salt_32(&conn)? {
            Some(salt_arr) => salt_arr,
            None => {
                let salt_arr = kdf::generate_salt();
                db::set_vault_salt(&conn, &salt_arr)?;
                salt_arr
            }
        };

        let account = keychain::salt_scoped_account(project, &salt);
        let password_opt = password.into();

        // Check salt-scoped keychain entry first; verify before trusting.
        if let Some(cached) = keychain::load_key_for_account(&account, project)? {
            if verify_or_init_project_key(&conn, project, &cached, false)? {
                return Self::from_connection(conn, project, scope, cached);
            }
            let _ = keychain::delete_key_for_account(&account);
        }

        let pwd = match password_opt {
            Some(p) if !p.is_empty() => p,
            _ => anyhow::bail!("master password required to unlock vault for project '{project}'"),
        };

        let derived = kdf::derive_key(pwd, &salt)?;
        if !verify_or_init_project_key(&conn, project, &derived, true)? {
            anyhow::bail!("invalid master password for project '{project}'");
        }
        let _ = keychain::store_key_for_account(&account, &derived);

        Self::from_connection(conn, project, scope, derived)
    }

    /// Open a VaultClient using an existing verified cached key from keychain if available.
    /// Returns `Ok(Some(client))` if a valid cached key exists, or `Ok(None)` otherwise.
    pub fn open_with_cached_key(
        db_path: &Path,
        project: &str,
        scope: &str,
    ) -> anyhow::Result<Option<Self>> {
        if !db_path.exists() {
            return Ok(None);
        }
        let conn = db::open_db(db_path)?;
        let Some(salt) = read_salt_32(&conn)? else {
            return Ok(None);
        };
        let account = keychain::salt_scoped_account(project, &salt);
        if let Some(key) = keychain::load_key_for_account(&account, project)? {
            if verify_or_init_project_key(&conn, project, &key, false)? {
                return Ok(Some(Self::from_connection(conn, project, scope, key)?));
            }
            let _ = keychain::delete_key_for_account(&account);
        }
        Ok(None)
    }

    /// Construct a VaultClient from an existing rusqlite connection and encryption key.
    /// Useful for in-memory and test setups. Initializes the database schema if needed.
    pub fn from_connection(
        conn: rusqlite::Connection,
        project: &str,
        scope: &str,
        key: [u8; 32],
    ) -> anyhow::Result<Self> {
        db::init_db(&conn)?;
        Ok(Self {
            conn,
            project: project.to_string(),
            scope: scope.to_string(),
            key,
        })
    }

    /// Open an in-memory VaultClient with a generated salt and derived key (useful in tests).
    pub fn open_in_memory(project: &str, scope: &str, password: &str) -> anyhow::Result<Self> {
        let conn = db::open_in_memory()?;
        let salt = kdf::generate_salt();
        db::set_vault_salt(&conn, &salt)?;
        let key = kdf::derive_key(password, &salt)?;
        Self::from_connection(conn, project, scope, key)
    }

    /// Get current project name.
    pub fn project(&self) -> &str {
        &self.project
    }

    /// Get current scope name.
    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// Get encryption key reference.
    pub fn key(&self) -> &[u8; 32] {
        &self.key
    }

    /// Get reference to underlying SQLite connection.
    pub fn connection(&self) -> &rusqlite::Connection {
        &self.conn
    }

    /// Encrypts `value` with `crypto::encrypt` using `self.key`, upserts into the `secrets` table,
    /// and records an `AuditAction::Write` audit entry.
    pub fn set(&self, key: &str, value: &str) -> anyhow::Result<()> {
        let encrypted = crypto::encrypt(&self.key, value)
            .with_context(|| format!("failed to encrypt secret for key '{key}'"))?;
        let now = chrono::Utc::now().timestamp();

        self.conn
            .execute(
                r#"
                INSERT INTO secrets (project, scope, key, value_blob, created_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                ON CONFLICT(project, scope, key) DO UPDATE SET
                    value_blob = excluded.value_blob,
                    updated_at = excluded.updated_at;
                "#,
                rusqlite::params![&self.project, &self.scope, key, &encrypted, now, now],
            )
            .with_context(|| format!("failed to persist secret for key '{key}' in database"))?;

        audit::record_audit(
            &self.conn,
            &self.project,
            &self.scope,
            key,
            AuditAction::Write,
        )
        .with_context(|| format!("failed to record write audit log for key '{key}'"))?;

        Ok(())
    }

    /// Selects `value_blob` from `secrets` for the current project and scope.
    /// If found, decrypts with `crypto::decrypt` and records `AuditAction::Read`.
    /// If not found, returns `Ok(None)`.
    pub fn get(&self, key: &str) -> anyhow::Result<Option<String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT value_blob FROM secrets WHERE project = ?1 AND scope = ?2 AND key = ?3",
            )
            .context("failed to prepare select secret query")?;

        let mut rows = stmt
            .query(rusqlite::params![&self.project, &self.scope, key])
            .context("failed to execute select secret query")?;

        if let Some(row) = rows.next().context("failed to read secret row")? {
            let value_blob: Vec<u8> = row.get(0).context("failed to read value_blob column")?;
            let decrypted = crypto::decrypt(&self.key, &value_blob)
                .with_context(|| format!("failed to decrypt secret for key '{key}'"))?;

            audit::record_audit(
                &self.conn,
                &self.project,
                &self.scope,
                key,
                AuditAction::Read,
            )
            .with_context(|| format!("failed to record read audit log for key '{key}'"))?;

            Ok(Some(decrypted))
        } else {
            Ok(None)
        }
    }

    /// Returns list of keys present in `secrets` table for this project and scope, sorted alphabetically.
    pub fn list(&self) -> anyhow::Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT key FROM secrets WHERE project = ?1 AND scope = ?2 ORDER BY key ASC")
            .context("failed to prepare list secrets query")?;

        let keys = stmt
            .query_map(rusqlite::params![&self.project, &self.scope], |row| {
                row.get(0)
            })
            .context("failed to execute list secrets query")?
            .collect::<Result<Vec<String>, _>>()
            .context("failed to read secret keys")?;

        Ok(keys)
    }

    /// Deletes the secret row from `secrets` and records `AuditAction::Delete`.
    pub fn delete(&self, key: &str) -> anyhow::Result<()> {
        let rows_affected = self
            .conn
            .execute(
                "DELETE FROM secrets WHERE project = ?1 AND scope = ?2 AND key = ?3",
                rusqlite::params![&self.project, &self.scope, key],
            )
            .with_context(|| format!("failed to delete secret for key '{key}'"))?;

        if rows_affected > 0 {
            audit::record_audit(
                &self.conn,
                &self.project,
                &self.scope,
                key,
                AuditAction::Delete,
            )
            .with_context(|| format!("failed to record delete audit log for key '{key}'"))?;
        }

        Ok(())
    }

    /// Retrieves and decrypts all secrets for the current project and scope.
    /// Records AuditAction::Read for each key decrypted and returned per SPEC F11.
    pub fn get_all(&self) -> anyhow::Result<HashMap<String, String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT key, value_blob FROM secrets WHERE project = ?1 AND scope = ?2 ORDER BY key ASC",
            )
            .context("failed to prepare get_all secrets query")?;

        let rows = stmt
            .query_map(rusqlite::params![&self.project, &self.scope], |row| {
                let key: String = row.get(0)?;
                let value_blob: Vec<u8> = row.get(1)?;
                Ok((key, value_blob))
            })
            .context("failed to execute get_all query")?;

        let mut result = HashMap::new();
        for item in rows {
            let (key, value_blob) = item.context("failed to read row in get_all")?;
            let decrypted = crypto::decrypt(&self.key, &value_blob)
                .with_context(|| format!("failed to decrypt secret for key '{key}'"))?;

            audit::record_audit(
                &self.conn,
                &self.project,
                &self.scope,
                &key,
                AuditAction::Read,
            )
            .with_context(|| format!("failed to record read audit log for key '{key}'"))?;

            result.insert(key, decrypted);
        }

        Ok(result)
    }

    /// Retrieves audit records for this project, newest first.
    pub fn get_audit_log(&self) -> anyhow::Result<Vec<audit::AuditEntry>> {
        audit::get_audit_log(&self.conn, &self.project)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_test_client() -> VaultClient {
        let conn = rusqlite::Connection::open_in_memory().expect("open in memory should succeed");
        let key = [0x42u8; 32];
        VaultClient::from_connection(conn, "my-project", "default", key)
            .expect("client creation should succeed")
    }

    #[test]
    fn test_set_and_get() {
        let client = setup_test_client();

        // Getting non-existent key returns None
        let missing = client.get("NONEXISTENT").unwrap();
        assert_eq!(missing, None);

        // Set and get
        client.set("API_KEY", "super_secret_value_123").unwrap();
        let value = client.get("API_KEY").unwrap();
        assert_eq!(value, Some("super_secret_value_123".to_string()));

        // Verify stored value in database is encrypted binary blob, not plaintext
        let raw_blob: Vec<u8> = client
            .connection()
            .query_row(
                "SELECT value_blob FROM secrets WHERE key = 'API_KEY'",
                [],
                |row| row.get(0),
            )
            .unwrap();

        assert_ne!(raw_blob, b"super_secret_value_123");
        assert!(!String::from_utf8_lossy(&raw_blob).contains("super_secret_value_123"));
    }

    #[test]
    fn test_upsert_behavior() {
        let client = setup_test_client();

        client.set("DB_URL", "postgres://localhost/v1").unwrap();
        assert_eq!(
            client.get("DB_URL").unwrap(),
            Some("postgres://localhost/v1".to_string())
        );

        // Update existing key
        client.set("DB_URL", "postgres://localhost/v2").unwrap();
        assert_eq!(
            client.get("DB_URL").unwrap(),
            Some("postgres://localhost/v2".to_string())
        );

        // Verify exactly one row exists in the secrets table
        let count: i64 = client
            .connection()
            .query_row(
                "SELECT COUNT(*) FROM secrets WHERE project = 'my-project' AND key = 'DB_URL'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn test_list_secrets() {
        let client = setup_test_client();

        assert_eq!(client.list().unwrap(), Vec::<String>::new());

        client.set("ZEBRA", "1").unwrap();
        client.set("APPLE", "2").unwrap();
        client.set("MANGO", "3").unwrap();

        let keys = client.list().unwrap();
        assert_eq!(keys, vec!["APPLE", "MANGO", "ZEBRA"]);
    }

    #[test]
    fn test_delete_secret() {
        let client = setup_test_client();

        client.set("TOKEN", "temp_token").unwrap();
        assert_eq!(client.get("TOKEN").unwrap(), Some("temp_token".to_string()));

        client.delete("TOKEN").unwrap();
        assert_eq!(client.get("TOKEN").unwrap(), None);
        assert!(client.list().unwrap().is_empty());

        // Deleting non-existent key does not fail
        client.delete("NON_EXISTENT_KEY").unwrap();
    }

    #[test]
    fn test_get_all() {
        let client = setup_test_client();

        client.set("HOST", "127.0.0.1").unwrap();
        client.set("PORT", "8080").unwrap();
        client.set("DEBUG", "true").unwrap();

        let all = client.get_all().unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all.get("HOST").map(|s| s.as_str()), Some("127.0.0.1"));
        assert_eq!(all.get("PORT").map(|s| s.as_str()), Some("8080"));
        assert_eq!(all.get("DEBUG").map(|s| s.as_str()), Some("true"));

        // Verify that get_all recorded AuditAction::Read for each decrypted secret per SPEC F11
        let logs = client.get_audit_log().unwrap();
        let read_logs: Vec<&audit::AuditEntry> = logs
            .iter()
            .filter(|l| l.action == AuditAction::Read)
            .collect();
        assert_eq!(read_logs.len(), 3);
        let mut read_keys: Vec<&str> = read_logs.iter().map(|l| l.key.as_str()).collect();
        read_keys.sort();
        assert_eq!(read_keys, vec!["DEBUG", "HOST", "PORT"]);
    }

    #[test]
    fn test_audit_log_generation() {
        let client = setup_test_client();

        // Set produces Write
        client.set("AUDITED_KEY", "value_1").unwrap();

        // Get produces Read
        client.get("AUDITED_KEY").unwrap();

        // Delete produces Delete
        client.delete("AUDITED_KEY").unwrap();

        // Verify audit log entries (ordered newest first)
        let logs = client.get_audit_log().unwrap();
        assert_eq!(logs.len(), 3);

        assert_eq!(logs[0].action, AuditAction::Delete);
        assert_eq!(logs[0].key, "AUDITED_KEY");
        assert_eq!(logs[0].project, "my-project");
        assert_eq!(logs[0].scope, "default");

        assert_eq!(logs[1].action, AuditAction::Read);
        assert_eq!(logs[1].key, "AUDITED_KEY");

        assert_eq!(logs[2].action, AuditAction::Write);
        assert_eq!(logs[2].key, "AUDITED_KEY");
    }

    #[test]
    fn test_scope_isolation() {
        let temp_dir = tempfile::tempdir().unwrap();
        let db_path = temp_dir.path().join("scope_test.db");
        let project = "scope-project";
        let key = [0x33u8; 32];

        // Ensure database initialized
        let conn1 = db::open_db(&db_path).unwrap();
        let client_default = VaultClient::from_connection(conn1, project, "default", key).unwrap();

        client_default
            .set("DATABASE_URL", "postgres://prod/db")
            .unwrap();

        // Second client pointing to same database file but different scope "staging"
        let conn2 = db::open_db(&db_path).unwrap();
        let client_staging = VaultClient::from_connection(conn2, project, "staging", key).unwrap();

        client_staging
            .set("DATABASE_URL", "postgres://stage/db")
            .unwrap();

        // Verify each scope retrieves its own secret
        assert_eq!(
            client_default.get("DATABASE_URL").unwrap(),
            Some("postgres://prod/db".to_string())
        );
        assert_eq!(
            client_staging.get("DATABASE_URL").unwrap(),
            Some("postgres://stage/db".to_string())
        );

        // Verify list for each scope
        assert_eq!(client_default.list().unwrap(), vec!["DATABASE_URL"]);
        assert_eq!(client_staging.list().unwrap(), vec!["DATABASE_URL"]);

        // Deleting from default does not affect staging
        client_default.delete("DATABASE_URL").unwrap();
        assert_eq!(client_default.get("DATABASE_URL").unwrap(), None);
        assert_eq!(
            client_staging.get("DATABASE_URL").unwrap(),
            Some("postgres://stage/db".to_string())
        );
    }

    #[test]
    fn test_project_isolation() {
        let temp_dir = tempfile::tempdir().unwrap();
        let db_path = temp_dir.path().join("proj_test.db");
        let key = [0x55u8; 32];

        let conn1 = db::open_db(&db_path).unwrap();
        let client_a = VaultClient::from_connection(conn1, "project-a", "default", key).unwrap();
        client_a.set("SECRET_A", "val_a").unwrap();

        let conn2 = db::open_db(&db_path).unwrap();
        let client_b = VaultClient::from_connection(conn2, "project-b", "default", key).unwrap();

        // Project B should not see Project A's secret
        assert_eq!(client_b.get("SECRET_A").unwrap(), None);
        assert_eq!(client_b.list().unwrap(), Vec::<String>::new());

        // Project B's audit log should not contain Project A's audit events
        let logs_b = client_b.get_audit_log().unwrap();
        assert!(logs_b.is_empty());

        let logs_a = client_a.get_audit_log().unwrap();
        assert_eq!(logs_a.len(), 1);
        assert_eq!(logs_a[0].project, "project-a");
    }

    #[test]
    fn test_open_file_db_lifecycle() {
        let temp_dir = tempfile::tempdir().unwrap();
        let db_path = temp_dir.path().join("vault.db");
        let project = "lifecycle-project";
        let password = "super_secure_master_password";

        // Clean any keychain state for this project
        let _ = delete_key(project);

        // First open: generates salt, derives key, caches in keychain
        {
            let client = VaultClient::open(&db_path, project, "default", password)
                .expect("first VaultClient::open should succeed");
            client.set("MY_SECRET", "persisted_value").unwrap();
        }

        // Second open: uses existing db and cached key
        {
            let client = VaultClient::open(&db_path, project, "default", password)
                .expect("second VaultClient::open should succeed");
            let secret = client.get("MY_SECRET").unwrap();
            assert_eq!(secret, Some("persisted_value".to_string()));
        }

        // Clean up keychain
        let _ = delete_key(project);
    }

    #[test]
    fn test_wrong_key_decryption_error() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();

        let key1 = [0x11u8; 32];
        let key2 = [0x22u8; 32];

        // Store encrypted secret with key1 directly in DB
        let encrypted = crypto::encrypt(&key1, "secret_message").unwrap();
        conn.execute(
            "INSERT INTO secrets (project, scope, key, value_blob, created_at, updated_at) VALUES ('p', 'default', 'K', ?1, 0, 0)",
            rusqlite::params![&encrypted],
        ).unwrap();

        // Client using key2 fails to decrypt
        let client_wrong_key = VaultClient::from_connection(conn, "p", "default", key2).unwrap();
        let result = client_wrong_key.get("K");
        assert!(result.is_err(), "decryption with wrong key must fail");
    }

    #[test]
    fn test_wrong_password_does_not_poison_keychain() {
        let temp_dir = tempfile::tempdir().unwrap();
        let db_path = temp_dir.path().join("vault.db");
        let project = "poison-check-project";
        clear_fallback_keychain();

        // First open with valid password creates check_blob and caches key.
        {
            let client = VaultClient::open(&db_path, project, "default", "right-pw").unwrap();
            client.set("K", "v").unwrap();
        }
        // Clear cached key so next open derives from password.
        lock_project(&db_path, project).unwrap();

        // Opening with wrong password must fail and must NOT cache wrong key.
        let wrong = VaultClient::open(&db_path, project, "default", "wrong-pw");
        assert!(wrong.is_err(), "wrong password must be rejected");
        assert!(
            VaultClient::open_with_cached_key(&db_path, project, "default")
                .unwrap()
                .is_none(),
            "wrong password must not poison keychain"
        );

        // Opening with right password succeeds.
        let ok = VaultClient::open(&db_path, project, "default", "right-pw").unwrap();
        assert_eq!(ok.get("K").unwrap(), Some("v".to_string()));
        lock_project(&db_path, project).unwrap();
    }

    #[test]
    fn test_salt_scoped_isolation_for_same_project_name() {
        let temp_dir = tempfile::tempdir().unwrap();
        let db_a = temp_dir.path().join("a.db");
        let db_b = temp_dir.path().join("b.db");
        let project = "shared-name";
        clear_fallback_keychain();

        let client_a = VaultClient::open(&db_a, project, "default", "pw-alpha").unwrap();
        client_a.set("SECRET", "from-a").unwrap();

        let client_b = VaultClient::open(&db_b, project, "default", "pw-beta").unwrap();
        client_b.set("SECRET", "from-b").unwrap();

        // Both vaults must reopen with their own cached keys without colliding.
        let reopened_a = VaultClient::open_with_cached_key(&db_a, project, "default")
            .unwrap()
            .expect("vault A cached key should verify");
        let reopened_b = VaultClient::open_with_cached_key(&db_b, project, "default")
            .unwrap()
            .expect("vault B cached key should verify");

        assert_eq!(
            reopened_a.get("SECRET").unwrap(),
            Some("from-a".to_string())
        );
        assert_eq!(
            reopened_b.get("SECRET").unwrap(),
            Some("from-b".to_string())
        );

        lock_project(&db_a, project).unwrap();
        lock_project(&db_b, project).unwrap();
    }
}
