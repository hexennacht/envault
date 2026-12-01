use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use anyhow::Context;
use clap::{Parser, Subcommand};

use crate::vault::VaultClient;

pub mod audit;
pub mod export;
pub mod run;
pub mod validate;
pub mod vscode;

pub use audit::handle_audit;
pub use export::{ExportFormat, ExportOptions, handle_export};
pub use run::{build_env_map, handle_run, handle_run_with_options, handle_run_with_schema};
pub use validate::{handle_validate, resolve_schema_path};
pub use vscode::handle_vscode_init;

/// Resolves the default scope from `config.toml` (if available), falling back to `"default"`.
pub fn resolve_default_scope() -> String {
    if let Ok(Some(config)) = crate::config::load_config()
        && let Some(default_scope) = config.default_scope.filter(|s| !s.trim().is_empty())
    {
        return default_scope;
    }
    "default".to_string()
}

/// Command-line arguments for envault.
#[derive(Parser, Debug, Clone)]
#[command(
    name = "envault",
    version,
    about = "Encrypted environment secret manager with schema enforcement",
    long_about = None
)]
pub struct Cli {
    /// Override the detected project name
    #[arg(long, global = true)]
    pub project: Option<String>,

    /// Environment scope
    #[arg(long, global = true, default_value_t = resolve_default_scope())]
    pub scope: String,

    /// Vault database path [default: ~/.config/envault/vault.db]
    #[arg(long, global = true)]
    pub db: Option<PathBuf>,

    /// Never prompt for a master password on stdin; fail if no cached key or ENVAULT_PASSWORD is available
    #[arg(long, global = true)]
    pub non_interactive: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

pub type Command = Commands;

/// Available subcommands for envault CLI.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum Commands {
    /// Store an encrypted secret (KEY=VALUE)
    Set {
        /// Key-value pair in KEY=VALUE format
        key_val: String,
    },
    /// Retrieve and decrypt a secret by key
    Get {
        /// Secret key to retrieve
        key: String,
    },
    /// List all secret keys for the current project and scope
    List,
    /// Delete a secret by key
    #[command(alias = "rm")]
    Delete {
        /// Secret key to delete
        key: String,
    },
    /// Run a command with decrypted secrets injected as environment variables
    Run {
        /// Optional path to schema file for default merging and validation
        #[arg(long)]
        schema: Option<PathBuf>,
        /// Validate secrets against schema before spawning command
        #[arg(long)]
        validate: bool,
        #[arg(trailing_var_arg = true, required = true)]
        command: Vec<String>,
    },
    /// Export decrypted secrets safely (v1: --format env)
    Export {
        /// Output format
        #[arg(long, value_enum, default_value_t = ExportFormat::Env)]
        format: ExportFormat,
        /// Destination file path (must be gitignored or --force; never tracked/resource dirs)
        #[arg(long)]
        output: Option<PathBuf>,
        /// Optional path to schema file
        #[arg(long)]
        schema: Option<PathBuf>,
        /// Validate secrets against schema before writing output
        #[arg(long)]
        validate: bool,
        /// Override missing/unignored Git status (never overrides tracked files, symlinks, or resource/build dirs)
        #[arg(long)]
        force: bool,
    },
    /// Validate stored secrets against a schema file
    Validate {
        #[arg(long)]
        schema: Option<PathBuf>,
    },
    /// Print the audit log for the current project
    Audit,
    /// Unlock the vault for the current project and cache the verified key in the OS keychain
    Unlock,
    /// Remove the cached key for the current project from the OS keychain
    Lock,
    /// Advisory Java toolchain and Spring placeholder diagnostics
    Java {
        #[command(subcommand)]
        command: JavaCommands,
    },
    /// Visual Studio Code workspace integration
    Vscode {
        #[command(subcommand)]
        command: VscodeCommands,
    },
}

/// Subcommands for `envault java`.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum JavaCommands {
    /// Check detected Java version and Spring placeholder coverage
    Check {
        /// Optional minimum Java major version to enforce (e.g. 17 or 21)
        #[arg(long)]
        min: Option<u32>,
    },
}

/// Subcommands for `envault vscode`.
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum VscodeCommands {
    /// Generate create-if-absent .vscode templates and update .gitignore
    Init {
        /// Preview planned actions without modifying any files
        #[arg(long)]
        dry_run: bool,
    },
}

/// Expands `~` or `~/...` in a path using the user's home directory.
pub fn expand_tilde(path: &Path) -> anyhow::Result<PathBuf> {
    let path_str = path.to_string_lossy();
    if path_str == "~" {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .context("failed to determine home directory for tilde expansion")?;
        return Ok(PathBuf::from(home));
    }
    if let Some(stripped) = path_str.strip_prefix("~/") {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .context("failed to determine home directory for tilde expansion")?;
        return Ok(PathBuf::from(home).join(stripped));
    }
    #[cfg(windows)]
    if let Some(stripped) = path_str.strip_prefix("~\\") {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .context("failed to determine home directory for tilde expansion")?;
        return Ok(PathBuf::from(home).join(stripped));
    }
    Ok(path.to_path_buf())
}

/// Resolves the vault database path.
/// If `custom_db` is provided, expands `~` if needed.
/// If `custom_db` is `None`, checks `config.toml` for `db`, then falls back to `crate::vault::default_db_path()`.
/// Ensures the parent directory exists.
pub fn resolve_db_path(custom_db: Option<&Path>) -> anyhow::Result<PathBuf> {
    let path = match custom_db {
        Some(p) => expand_tilde(p)?,
        None => {
            if let Ok(Some(config)) = crate::config::load_config() {
                if let Some(db_path) = config.db {
                    expand_tilde(&db_path)?
                } else {
                    crate::vault::default_db_path()?
                }
            } else {
                crate::vault::default_db_path()?
            }
        }
    };

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| {
            format!(
                "failed to create database directory at {}",
                parent.display()
            )
        })?;
    }

    Ok(path)
}

/// Resolves the project name using current working directory if `project` is not provided.
pub fn resolve_project_name(project: Option<&str>) -> anyhow::Result<String> {
    let cwd = std::env::current_dir().context("failed to determine current working directory")?;
    resolve_project_name_from(project, &cwd)
}

/// Resolves the project name using `start_dir` for project detection if `project` is not provided.
pub fn resolve_project_name_from(
    project: Option<&str>,
    start_dir: &Path,
) -> anyhow::Result<String> {
    if let Some(trimmed) = project.map(str::trim).filter(|p| !p.is_empty()) {
        return Ok(trimmed.to_string());
    }
    let info = crate::project::detect_project(start_dir)
        .with_context(|| format!("failed to detect project from {}", start_dir.display()))?;
    Ok(info.name)
}

/// Text written before the master password prompt.
pub const PASSWORD_PROMPT: &str = "Enter master password: ";

/// Character that hides each typed password character.
pub const PASSWORD_MASK: char = '*';

/// Resolves the master password:
/// 1. Checks `ENVAULT_PASSWORD` environment variable first.
/// 2. If `!non_interactive` and stdin is interactive (a terminal), prompts the user without echo.
/// 3. In unit tests (`#[cfg(test)]`), falls back to a deterministic test password when non-interactive.
/// 4. In production non-TTY or `--non-interactive` mode, fails closed.
pub fn resolve_password_with_mode(non_interactive: bool) -> anyhow::Result<String> {
    if let Some(password) = std::env::var("ENVAULT_PASSWORD")
        .ok()
        .filter(|p| !p.is_empty())
    {
        return Ok(password);
    }

    if !non_interactive && std::io::stdin().is_terminal() {
        let config = rpassword::ConfigBuilder::new()
            .password_feedback_mask(PASSWORD_MASK)
            .build();
        let password = rpassword::prompt_password_with_config(PASSWORD_PROMPT, config)
            .context("failed to read master password from terminal")?;
        if password.is_empty() {
            anyhow::bail!("master password cannot be empty");
        }
        Ok(password)
    } else {
        #[cfg(test)]
        {
            let _ = non_interactive;
            if non_interactive {
                anyhow::bail!(
                    "no cached key available in --non-interactive mode; run 'envault unlock' in a terminal or set ENVAULT_PASSWORD"
                );
            }
            Ok("envault-default-password".to_string())
        }
        #[cfg(not(test))]
        {
            anyhow::bail!(
                "no cached key and stdin is not a terminal; run 'envault unlock' in a terminal or set ENVAULT_PASSWORD"
            )
        }
    }
}

/// Resolves the master password with interactive prompting enabled when stdin is a terminal.
pub fn resolve_password() -> anyhow::Result<String> {
    resolve_password_with_mode(false)
}

/// Handles the `set` subcommand.
pub fn handle_set<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
    key_val: &str,
) -> anyhow::Result<()> {
    let (key, value) = key_val.split_once('=').ok_or_else(|| {
        anyhow::anyhow!("invalid secret format '{}', expected KEY=VALUE", key_val)
    })?;

    let key = key.trim();
    if key.is_empty() {
        anyhow::bail!("secret key cannot be empty");
    }

    let client = VaultClient::open(db_path, project, scope, password)
        .with_context(|| format!("failed to open vault database at {}", db_path.display()))?;
    client.set(key, value)?;
    Ok(())
}

/// Retrieves a secret value without printing it (useful for programmatic testing).
pub fn get_secret_value<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
    key: &str,
) -> anyhow::Result<String> {
    let client = VaultClient::open(db_path, project, scope, password)
        .with_context(|| format!("failed to open vault database at {}", db_path.display()))?;

    client
        .get(key)?
        .ok_or_else(|| anyhow::anyhow!("secret '{key}' not found"))
}

/// Handles the `get` subcommand by printing the decrypted plaintext value to stdout.
pub fn handle_get<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
    key: &str,
) -> anyhow::Result<()> {
    let value = get_secret_value(db_path, project, scope, password, key)?;
    println!("{value}");
    Ok(())
}

/// Retrieves list of secret keys for current project and scope.
pub fn list_secret_keys<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
) -> anyhow::Result<Vec<String>> {
    let client = VaultClient::open(db_path, project, scope, password)
        .with_context(|| format!("failed to open vault database at {}", db_path.display()))?;
    client.list()
}

/// Handles the `list` subcommand by printing stored secret keys to stdout.
pub fn handle_list<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
) -> anyhow::Result<()> {
    let keys = list_secret_keys(db_path, project, scope, password)?;
    for key in keys {
        println!("{key}");
    }
    Ok(())
}

/// Handles the `delete` subcommand by deleting the specified secret.
pub fn handle_delete<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
    key: &str,
) -> anyhow::Result<()> {
    let client = VaultClient::open(db_path, project, scope, password)
        .with_context(|| format!("failed to open vault database at {}", db_path.display()))?;
    client.delete(key)?;
    Ok(())
}

fn resolve_vault_auth(
    db_path: &Path,
    project: &str,
    scope: &str,
    non_interactive: bool,
) -> anyhow::Result<Option<String>> {
    if VaultClient::open_with_cached_key(db_path, project, scope)?.is_some() {
        Ok(None)
    } else {
        Ok(Some(resolve_password_with_mode(non_interactive)?))
    }
}

/// Dispatches CLI command according to parsed arguments.
/// Vault DB creation and password resolution happen lazily only for commands that access the vault.
pub fn run_cli(args: Cli) -> anyhow::Result<()> {
    let command = match args.command {
        Some(cmd) => cmd,
        None => return Ok(()),
    };

    match command {
        Commands::Lock => {
            let db_path = resolve_db_path(args.db.as_deref())?;
            let project = resolve_project_name(args.project.as_deref())?;
            crate::vault::lock_project(&db_path, &project)?;
            eprintln!("Locked project '{project}'.");
        }
        Commands::Unlock => {
            let db_path = resolve_db_path(args.db.as_deref())?;
            let project = resolve_project_name(args.project.as_deref())?;
            let scope = args.scope;
            let password = resolve_vault_auth(&db_path, &project, &scope, args.non_interactive)?;
            let _client = VaultClient::open(&db_path, &project, &scope, password.as_deref())?;
            eprintln!("Unlocked project '{project}' in keychain.");
        }
        Commands::Set { key_val } => {
            let db_path = resolve_db_path(args.db.as_deref())?;
            let project = resolve_project_name(args.project.as_deref())?;
            let scope = args.scope;
            let password = resolve_vault_auth(&db_path, &project, &scope, args.non_interactive)?;
            handle_set(&db_path, &project, &scope, password.as_deref(), &key_val)?;
        }
        Commands::Get { key } => {
            let db_path = resolve_db_path(args.db.as_deref())?;
            let project = resolve_project_name(args.project.as_deref())?;
            let scope = args.scope;
            let password = resolve_vault_auth(&db_path, &project, &scope, args.non_interactive)?;
            handle_get(&db_path, &project, &scope, password.as_deref(), &key)?;
        }
        Commands::List => {
            let db_path = resolve_db_path(args.db.as_deref())?;
            let project = resolve_project_name(args.project.as_deref())?;
            let scope = args.scope;
            let password = resolve_vault_auth(&db_path, &project, &scope, args.non_interactive)?;
            handle_list(&db_path, &project, &scope, password.as_deref())?;
        }
        Commands::Delete { key } => {
            let db_path = resolve_db_path(args.db.as_deref())?;
            let project = resolve_project_name(args.project.as_deref())?;
            let scope = args.scope;
            let password = resolve_vault_auth(&db_path, &project, &scope, args.non_interactive)?;
            handle_delete(&db_path, &project, &scope, password.as_deref(), &key)?;
        }
        Commands::Run {
            schema,
            validate: validate_schema,
            command,
        } => {
            let db_path = resolve_db_path(args.db.as_deref())?;
            let project = resolve_project_name(args.project.as_deref())?;
            let scope = args.scope;
            let password = resolve_vault_auth(&db_path, &project, &scope, args.non_interactive)?;
            let code = run::handle_run_with_options(
                &db_path,
                &project,
                &scope,
                password.as_deref(),
                &command,
                schema.as_deref(),
                validate_schema,
            )?;
            if code != 0 {
                if std::env::var("ENVAULT_NO_EXIT").is_ok() {
                    anyhow::bail!("child process exited with code {}", code);
                }
                std::process::exit(code);
            }
        }
        Commands::Export {
            format,
            output,
            schema,
            validate: validate_schema,
            force,
        } => {
            let db_path = resolve_db_path(args.db.as_deref())?;
            let project = resolve_project_name(args.project.as_deref())?;
            let scope = args.scope;
            let password = resolve_vault_auth(&db_path, &project, &scope, args.non_interactive)?;
            export::handle_export(
                &db_path,
                &project,
                &scope,
                password.as_deref(),
                ExportOptions {
                    format,
                    output: output.as_deref(),
                    schema: schema.as_deref(),
                    validate: validate_schema,
                    force,
                },
            )?;
        }
        Commands::Java { command } => match command {
            JavaCommands::Check { min } => {
                let cwd = std::env::current_dir()
                    .context("failed to determine current working directory")?;
                let project_root = crate::project::detect_project(&cwd)
                    .map(|info| info.root)
                    .unwrap_or(cwd);
                let ok = crate::java::handle_java_check(&project_root, min)?;
                if !ok {
                    if std::env::var("ENVAULT_NO_EXIT").is_ok() {
                        anyhow::bail!("java check failed minimum version requirement");
                    }
                    std::process::exit(1);
                }
            }
        },
        Commands::Vscode { command } => match command {
            VscodeCommands::Init { dry_run } => {
                let cwd = std::env::current_dir()
                    .context("failed to determine current working directory")?;
                let project_root = crate::project::detect_project(&cwd)
                    .map(|info| info.root)
                    .unwrap_or(cwd);
                vscode::handle_vscode_init(&project_root, dry_run)?;
            }
        },
        Commands::Validate { schema } => {
            let db_path = resolve_db_path(args.db.as_deref())?;
            let project = resolve_project_name(args.project.as_deref())?;
            let scope = args.scope;
            let password = resolve_vault_auth(&db_path, &project, &scope, args.non_interactive)?;
            let ok = validate::handle_validate(
                &db_path,
                &project,
                &scope,
                password.as_deref(),
                schema.as_deref(),
            )?;
            if !ok {
                if std::env::var("ENVAULT_NO_EXIT").is_ok() {
                    anyhow::bail!("schema validation failed");
                }
                std::process::exit(1);
            }
        }
        Commands::Audit => {
            let db_path = resolve_db_path(args.db.as_deref())?;
            let project = resolve_project_name(args.project.as_deref())?;
            let scope = args.scope;
            let password = resolve_vault_auth(&db_path, &project, &scope, args.non_interactive)?;
            audit::handle_audit(&db_path, &project, &scope, password.as_deref())?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_clap_parse_subcommands() {
        let args = Cli::parse_from(["envault", "set", "FOO=bar"]);
        assert_eq!(
            args.command,
            Some(Commands::Set {
                key_val: "FOO=bar".to_string()
            })
        );
        assert_eq!(args.scope, "default");
        assert_eq!(args.project, None);
        assert_eq!(args.db, None);

        let args = Cli::parse_from(["envault", "get", "FOO"]);
        assert_eq!(
            args.command,
            Some(Commands::Get {
                key: "FOO".to_string()
            })
        );

        let args = Cli::parse_from(["envault", "list"]);
        assert_eq!(args.command, Some(Commands::List));

        let args = Cli::parse_from(["envault", "delete", "FOO"]);
        assert_eq!(
            args.command,
            Some(Commands::Delete {
                key: "FOO".to_string()
            })
        );

        let args = Cli::parse_from(["envault", "run", "--", "echo", "hello", "world"]);
        assert_eq!(
            args.command,
            Some(Commands::Run {
                schema: None,
                validate: false,
                command: vec!["echo".to_string(), "hello".to_string(), "world".to_string()]
            })
        );

        let args = Cli::parse_from([
            "envault",
            "run",
            "--validate",
            "--schema",
            "/tmp/.env.schema",
            "--",
            "java",
            "--version",
        ]);
        assert_eq!(
            args.command,
            Some(Commands::Run {
                schema: Some(PathBuf::from("/tmp/.env.schema")),
                validate: true,
                command: vec!["java".to_string(), "--version".to_string()]
            })
        );

        let args = Cli::parse_from([
            "envault",
            "export",
            "--format",
            "env",
            "--output",
            ".env.local",
            "--validate",
            "--force",
        ]);
        assert_eq!(
            args.command,
            Some(Commands::Export {
                format: ExportFormat::Env,
                output: Some(PathBuf::from(".env.local")),
                schema: None,
                validate: true,
                force: true,
            })
        );

        let args = Cli::parse_from(["envault", "java", "check", "--min", "17"]);
        assert_eq!(
            args.command,
            Some(Commands::Java {
                command: JavaCommands::Check { min: Some(17) }
            })
        );

        let args = Cli::parse_from(["envault", "vscode", "init", "--dry-run"]);
        assert_eq!(
            args.command,
            Some(Commands::Vscode {
                command: VscodeCommands::Init { dry_run: true }
            })
        );

        let args = Cli::parse_from(["envault", "validate", "--schema", "/path/to/.env.schema"]);
        assert_eq!(
            args.command,
            Some(Commands::Validate {
                schema: Some(PathBuf::from("/path/to/.env.schema"))
            })
        );

        let args = Cli::parse_from(["envault", "audit"]);
        assert_eq!(args.command, Some(Commands::Audit));

        let args = Cli::parse_from(["envault", "--non-interactive", "unlock"]);
        assert!(args.non_interactive);
        assert_eq!(args.command, Some(Commands::Unlock));

        let args = Cli::parse_from(["envault", "lock"]);
        assert_eq!(args.command, Some(Commands::Lock));
    }

    #[test]
    fn test_clap_parse_global_flags() {
        let args = Cli::parse_from([
            "envault",
            "--project",
            "my-project",
            "--scope",
            "staging",
            "--db",
            "/tmp/custom.db",
            "set",
            "KEY=VALUE",
        ]);
        assert_eq!(args.project.as_deref(), Some("my-project"));
        assert_eq!(args.scope, "staging");
        assert_eq!(args.db, Some(PathBuf::from("/tmp/custom.db")));
        assert_eq!(
            args.command,
            Some(Commands::Set {
                key_val: "KEY=VALUE".to_string()
            })
        );
    }

    #[test]
    fn test_resolve_project_name() {
        let explicit = resolve_project_name(Some("custom-proj")).unwrap();
        assert_eq!(explicit, "custom-proj");

        let temp = tempdir().unwrap();
        let proj_dir = temp.path().join("detected-proj");
        std::fs::create_dir(&proj_dir).unwrap();
        std::fs::write(
            proj_dir.join("Cargo.toml"),
            "[package]\nname = \"detected-proj\"",
        )
        .unwrap();

        let detected = resolve_project_name_from(None, &proj_dir).unwrap();
        assert_eq!(detected, "detected-proj");
    }

    #[test]
    fn test_resolve_db_path_and_mkdir() {
        let temp = tempdir().unwrap();
        let nested_db = temp.path().join("nested").join("dir").join("test.db");
        assert!(!nested_db.parent().unwrap().exists());

        let resolved = resolve_db_path(Some(&nested_db)).unwrap();
        assert_eq!(resolved, nested_db);
        assert!(nested_db.parent().unwrap().exists());
    }

    #[test]
    fn test_handle_set_and_get_value() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("test.db");
        let project = "test-project-set-get";
        let scope = "default";
        let password = "pass";

        handle_set(
            &db_path,
            project,
            scope,
            password,
            "DATABASE_URL=postgres://localhost:5432/db",
        )
        .unwrap();

        let val = get_secret_value(&db_path, project, scope, password, "DATABASE_URL").unwrap();
        assert_eq!(val, "postgres://localhost:5432/db");

        // Non-existent key returns error
        let err = get_secret_value(&db_path, project, scope, password, "NON_EXISTENT");
        assert!(err.is_err());
    }

    #[test]
    fn test_handle_list_and_delete() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("test.db");
        let project = "test-project-list-delete";
        let scope = "default";
        let password = "pass";

        handle_set(&db_path, project, scope, password, "B_KEY=b").unwrap();
        handle_set(&db_path, project, scope, password, "A_KEY=a").unwrap();
        handle_set(&db_path, project, scope, password, "C_KEY=c").unwrap();

        let keys = list_secret_keys(&db_path, project, scope, password).unwrap();
        assert_eq!(keys, vec!["A_KEY", "B_KEY", "C_KEY"]);

        handle_delete(&db_path, project, scope, password, "B_KEY").unwrap();

        let keys_after = list_secret_keys(&db_path, project, scope, password).unwrap();
        assert_eq!(keys_after, vec!["A_KEY", "C_KEY"]);
    }

    #[test]
    fn test_handle_set_invalid_format() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("test.db");

        let err = handle_set(&db_path, "proj", "default", "pass", "NO_EQUALS_SIGN");
        assert!(err.is_err());

        let err2 = handle_set(&db_path, "proj", "default", "pass", "=NO_KEY");
        assert!(err2.is_err());
    }

    #[test]
    fn test_resolve_password_from_env_var() {
        // The env var short-circuit must not touch the terminal.
        // Safety: this test runs in the same process as other tests, so it sets and
        // removes the variable inside one critical section.
        let previous = std::env::var("ENVAULT_PASSWORD").ok();
        unsafe {
            std::env::set_var("ENVAULT_PASSWORD", "env-password-42");
        }
        let resolved = resolve_password().unwrap();
        match previous {
            Some(value) => unsafe { std::env::set_var("ENVAULT_PASSWORD", value) },
            None => unsafe { std::env::remove_var("ENVAULT_PASSWORD") },
        }
        assert_eq!(resolved, "env-password-42");
    }

    #[test]
    fn test_password_prompt_uses_mask_feedback() {
        // rpassword only writes mask characters when the input is a real terminal.
        // This test pins the config values. The end-to-end mask check lives in
        // tests/cli_password_mask_test.rs, which drives a pseudo terminal.
        assert_eq!(PASSWORD_MASK, '*');
        assert_eq!(PASSWORD_PROMPT, "Enter master password: ");
    }

    #[test]
    fn test_resolve_password_non_interactive_fails_without_env() {
        let previous = std::env::var("ENVAULT_PASSWORD").ok();
        unsafe {
            std::env::remove_var("ENVAULT_PASSWORD");
        }
        let err = resolve_password_with_mode(true);
        if let Some(value) = previous {
            unsafe { std::env::set_var("ENVAULT_PASSWORD", value) };
        }
        assert!(err.is_err());
    }
}
