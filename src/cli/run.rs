use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::Context;

use crate::schema::types::SchemaEntry;
use crate::vault::VaultClient;

/// Resolved vault secrets, optional parsed schema entries, and merged environment map.
pub(crate) struct ResolvedEnvBundle {
    pub env_map: BTreeMap<String, String>,
    pub schema_entries: Option<Vec<SchemaEntry>>,
    pub secrets: HashMap<String, String>,
}

/// Opens the vault, reads all secrets, optionally resolves/parses the schema, and merges
/// schema defaults with vault secrets (vault values always take precedence).
pub(crate) fn load_env_bundle<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
    custom_schema_path: Option<&Path>,
    strict_schema: bool,
) -> anyhow::Result<ResolvedEnvBundle> {
    let client = VaultClient::open(db_path, project, scope, password)
        .with_context(|| format!("failed to open vault database at {}", db_path.display()))?;
    let secrets = client.get_all().with_context(|| {
        format!("failed to retrieve secrets for project '{project}', scope '{scope}'")
    })?;

    let schema_entries = match crate::cli::validate::resolve_schema_path(custom_schema_path) {
        Ok(Some(schema_path)) => match crate::schema::parser::parse_schema_file(&schema_path) {
            Ok(entries) => Some(entries),
            Err(err) => {
                if strict_schema {
                    return Err(err).with_context(|| {
                        format!("failed to parse schema file at {}", schema_path.display())
                    });
                }
                eprintln!(
                    "warning: failed to parse schema file at {}: {err}",
                    schema_path.display()
                );
                None
            }
        },
        Ok(None) => None,
        Err(err) => {
            if strict_schema {
                return Err(err);
            }
            eprintln!("warning: failed to resolve schema path: {err}");
            None
        }
    };

    let mut env_map = BTreeMap::new();
    // Merge schema default values first (L5: default_used_when_vault_absent)
    if let Some(entries) = &schema_entries {
        for entry in entries {
            if let Some(default_val) = &entry.default_value {
                env_map.insert(entry.key.clone(), default_val.clone());
            }
        }
    }

    // Vault secrets override schema defaults (L5: vault_overrides_default)
    for (key, val) in &secrets {
        env_map.insert(key.clone(), val.clone());
    }

    Ok(ResolvedEnvBundle {
        env_map,
        schema_entries,
        secrets,
    })
}

/// Builds the sorted environment variable map for a project and scope by loading vault
/// secrets and merging schema default values (with vault values taking precedence).
pub fn build_env_map<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
    custom_schema_path: Option<&Path>,
    strict_schema: bool,
) -> anyhow::Result<BTreeMap<String, String>> {
    let bundle = load_env_bundle(
        db_path,
        project,
        scope,
        password,
        custom_schema_path,
        strict_schema,
    )?;
    Ok(bundle.env_map)
}

/// Handles the `run` subcommand by decrypting all secrets for the given project and scope,
/// merging schema default values, injecting them into the child process environment,
/// spawning the command, and returning its exit status code.
pub fn handle_run<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
    command: &[String],
) -> anyhow::Result<i32> {
    handle_run_with_schema(db_path, project, scope, password, command, None)
}

/// Handles the `run` subcommand with an optional explicit schema path.
pub fn handle_run_with_schema<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
    command: &[String],
    custom_schema_path: Option<&Path>,
) -> anyhow::Result<i32> {
    handle_run_with_options(
        db_path,
        project,
        scope,
        password,
        command,
        custom_schema_path,
        false,
    )
}

/// Handles the `run` subcommand with an optional explicit schema path and pre-spawn schema validation.
pub fn handle_run_with_options<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
    command: &[String],
    custom_schema_path: Option<&Path>,
    validate_schema: bool,
) -> anyhow::Result<i32> {
    if command.is_empty() {
        anyhow::bail!("no command specified to run");
    }

    let strict_schema = validate_schema || custom_schema_path.is_some();
    let bundle = load_env_bundle(
        db_path,
        project,
        scope,
        password,
        custom_schema_path,
        strict_schema,
    )?;

    if validate_schema {
        match bundle.schema_entries.as_deref() {
            Some(entries) => {
                let errors = crate::schema::validator::validate(entries, &bundle.secrets);
                if !errors.is_empty() {
                    let output = crate::cli::validate::format_validation_output(
                        project, scope, entries, &errors,
                    );
                    eprint!("{output}");
                    anyhow::bail!("schema validation failed");
                }
            }
            None => {
                eprintln!("warning: no .env.schema found; skipping schema validation");
            }
        }
    }

    let program = &command[0];
    let args = &command[1..];

    let mut cmd = std::process::Command::new(program);
    cmd.args(args);
    for (key, val) in bundle.env_map {
        cmd.env(key, val);
    }
    cmd.stdin(std::process::Stdio::inherit());
    cmd.stdout(std::process::Stdio::inherit());
    cmd.stderr(std::process::Stdio::inherit());

    let mut child = cmd
        .spawn()
        .with_context(|| format!("failed to spawn child process '{program}'"))?;
    let status = child
        .wait()
        .with_context(|| format!("failed to wait for child process '{program}'"))?;

    let exit_code = match status.code() {
        Some(code) => code,
        None => {
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                status.signal().map(|s| 128 + s).unwrap_or(1)
            }
            #[cfg(not(unix))]
            {
                1
            }
        }
    };

    Ok(exit_code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_handle_run_empty_command() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("vault.db");
        let result = handle_run(&db_path, "test", "default", "pass", &[]);
        assert!(result.is_err());
    }

    #[test]
    fn test_handle_run_command_execution() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("vault.db");
        let project = "test-proj-run-cmd-exec";
        let client = VaultClient::open(&db_path, project, "default", "pass").unwrap();
        client.set("RUN_TEST_KEY", "run_test_val").unwrap();

        // Run a simple command: true (should exit 0)
        #[cfg(unix)]
        {
            let code =
                handle_run(&db_path, project, "default", "pass", &["true".to_string()]).unwrap();
            assert_eq!(code, 0);

            // Run false (should exit 1)
            let code =
                handle_run(&db_path, project, "default", "pass", &["false".to_string()]).unwrap();
            assert_eq!(code, 1);
        }
    }

    #[test]
    fn test_handle_run_injects_env() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("vault.db");
        let out_file = temp.path().join("env_out.txt");
        let project = "test-proj-run-inject-env";

        let client = VaultClient::open(&db_path, project, "default", "pass").unwrap();
        client.set("MY_SECRET_VAR", "super_secret_42").unwrap();

        #[cfg(unix)]
        {
            let script = format!("printf '%s' \"$MY_SECRET_VAR\" > {}", out_file.display());
            let code = handle_run(
                &db_path,
                project,
                "default",
                "pass",
                &["sh".to_string(), "-c".to_string(), script],
            )
            .unwrap();
            assert_eq!(code, 0);

            let content = std::fs::read_to_string(&out_file).unwrap();
            assert_eq!(content, "super_secret_42");
        }
    }

    #[test]
    fn test_build_env_map_merges_defaults_and_vault_overrides() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("vault.db");
        let schema_path = temp.path().join(".env.schema");
        let project = "test-proj-build-env-map";

        std::fs::write(
            &schema_path,
            "APP_ENV=development\nPORT=8080\nNO_DEFAULT=\n",
        )
        .unwrap();

        let client = VaultClient::open(&db_path, project, "default", "pass").unwrap();
        client.set("PORT", "9090").unwrap();
        client.set("SECRET_KEY", "s3cr3t").unwrap();

        let env_map = build_env_map(
            &db_path,
            project,
            "default",
            "pass",
            Some(&schema_path),
            true,
        )
        .unwrap();

        assert_eq!(
            env_map.get("APP_ENV").map(String::as_str),
            Some("development")
        );
        assert_eq!(env_map.get("PORT").map(String::as_str), Some("9090"));
        assert_eq!(
            env_map.get("SECRET_KEY").map(String::as_str),
            Some("s3cr3t")
        );
        assert!(!env_map.contains_key("NO_DEFAULT"));
    }

    #[test]
    fn test_build_env_map_strict_vs_non_strict_schema_error() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("vault.db");
        let bad_schema = temp.path().join("bad.schema");
        let missing_schema = temp.path().join("missing.schema");
        let project = "test-proj-build-env-strict";

        std::fs::write(&bad_schema, "INVALID_LINE_WITHOUT_EQUALS\n").unwrap();

        let client = VaultClient::open(&db_path, project, "default", "pass").unwrap();
        client.set("FOO", "bar").unwrap();

        assert!(
            build_env_map(
                &db_path,
                project,
                "default",
                "pass",
                Some(&bad_schema),
                true
            )
            .is_err()
        );
        assert!(
            build_env_map(
                &db_path,
                project,
                "default",
                "pass",
                Some(&missing_schema),
                true
            )
            .is_err()
        );

        let non_strict_bad = build_env_map(
            &db_path,
            project,
            "default",
            "pass",
            Some(&bad_schema),
            false,
        )
        .unwrap();
        assert_eq!(non_strict_bad.get("FOO").map(String::as_str), Some("bar"));

        let non_strict_missing = build_env_map(
            &db_path,
            project,
            "default",
            "pass",
            Some(&missing_schema),
            false,
        )
        .unwrap();
        assert_eq!(
            non_strict_missing.get("FOO").map(String::as_str),
            Some("bar")
        );
    }

    #[test]
    fn test_handle_run_with_options_validate_blocks_spawn_on_error() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("vault.db");
        let schema_path = temp.path().join(".env.schema");
        let marker_file = temp.path().join("should_not_exist.txt");
        let project = "test-proj-run-validate";

        std::fs::write(&schema_path, "# @required\n# @type=port\nPORT=\n").unwrap();
        let client = VaultClient::open(&db_path, project, "default", "pass").unwrap();
        client.set("PORT", "not-a-port").unwrap();

        #[cfg(unix)]
        {
            let script = format!("touch {}", marker_file.display());
            let res = handle_run_with_options(
                &db_path,
                project,
                "default",
                "pass",
                &["sh".to_string(), "-c".to_string(), script],
                Some(&schema_path),
                true,
            );
            assert!(res.is_err());
            assert!(
                !marker_file.exists(),
                "child process must not spawn when schema validation fails"
            );

            client.set("PORT", "8080").unwrap();
            let code = handle_run_with_options(
                &db_path,
                project,
                "default",
                "pass",
                &["true".to_string()],
                Some(&schema_path),
                true,
            )
            .unwrap();
            assert_eq!(code, 0);
        }
    }
}
