use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use envault::cli::export::{
    ExportFormat, ExportOptions, handle_export, parse_env_line, serialize_env_entry,
};
use envault::cli::run::{build_env_map, handle_run_with_options};
use envault::vault::VaultClient;
use tempfile::tempdir;

fn init_git_repo(dir: &Path) {
    let status = Command::new("git")
        .arg("init")
        .arg("-q")
        .arg(dir)
        .status()
        .expect("git init should run");
    assert!(status.success(), "git init failed");
}

fn git_cmd(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .expect("git command should run");
    assert!(status.success(), "git {:?} failed", args);
}

#[test]
fn test_export_atomic_0644_becomes_0600() {
    let temp = tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    std::fs::write(repo.join(".gitignore"), ".env.local\n").unwrap();

    let out_path = repo.join(".env.local");
    std::fs::write(&out_path, "OLD=stale\n").unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let before_mode = std::fs::metadata(&out_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(before_mode, 0o644);
    }

    let db_path = temp.path().join("vault.db");
    let client = VaultClient::open(&db_path, "java-app", "default", "pass").unwrap();
    client.set("DB_PASS", "fresh_secret").unwrap();

    handle_export(
        &db_path,
        "java-app",
        "default",
        "pass",
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&out_path),
            schema: None,
            validate: false,
            force: false,
        },
    )
    .expect("export to gitignored .env.local should succeed");

    let contents = std::fs::read_to_string(&out_path).unwrap();
    assert_eq!(contents, "DB_PASS=fresh_secret\n");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let after_mode = std::fs::metadata(&out_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(after_mode, 0o600, "existing 0644 file must become 0600");
    }
}

#[test]
fn test_export_refuses_dotdot_resources_even_with_force() {
    let temp = tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir_all(repo.join("config")).unwrap();
    std::fs::create_dir_all(repo.join("src/main/resources")).unwrap();
    init_git_repo(&repo);
    std::fs::write(repo.join(".gitignore"), "*.properties\n").unwrap();

    let db_path = temp.path().join("vault.db");
    let client = VaultClient::open(&db_path, "java-app", "default", "pass").unwrap();
    client.set("API_KEY", "secret").unwrap();

    let bad_path = repo.join("config/../src/main/resources/app.properties");
    let err = handle_export(
        &db_path,
        "java-app",
        "default",
        "pass",
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&bad_path),
            schema: None,
            validate: false,
            force: true,
        },
    );
    assert!(
        err.is_err(),
        "config/../src/main/resources/app.properties must be refused even with --force"
    );
    assert!(!repo.join("src/main/resources/app.properties").exists());
}

#[test]
fn test_export_refuses_build_outputs_even_with_force() {
    let temp = tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    std::fs::write(repo.join(".gitignore"), ".env.local\n").unwrap();

    let db_path = temp.path().join("vault.db");
    let client = VaultClient::open(&db_path, "java-app", "default", "pass").unwrap();
    client.set("API_KEY", "secret").unwrap();

    for dir_name in ["target", "build", "out", "bin"] {
        let out_path = repo.join(dir_name).join(".env.local");
        let res = handle_export(
            &db_path,
            "java-app",
            "default",
            "pass",
            ExportOptions {
                format: ExportFormat::Env,
                output: Some(&out_path),
                schema: None,
                validate: false,
                force: true,
            },
        );
        assert!(
            res.is_err(),
            "build directory '{dir_name}' must be refused even with --force"
        );
        assert!(!out_path.exists());
    }
}

#[test]
fn test_export_refuses_symlink_target_and_ancestor() {
    #[cfg(unix)]
    {
        let temp = tempdir().unwrap();
        let repo = temp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        init_git_repo(&repo);
        std::fs::write(repo.join(".gitignore"), "*\n").unwrap();

        let db_path = temp.path().join("vault.db");
        let client = VaultClient::open(&db_path, "java-app", "default", "pass").unwrap();
        client.set("API_KEY", "secret").unwrap();

        // 1. Direct symlink target
        let real_target = repo.join("real.env");
        std::fs::write(&real_target, "ORIGINAL=1\n").unwrap();
        let sym_target = repo.join("sym.env");
        std::os::unix::fs::symlink(&real_target, &sym_target).unwrap();

        let res = handle_export(
            &db_path,
            "java-app",
            "default",
            "pass",
            ExportOptions {
                format: ExportFormat::Env,
                output: Some(&sym_target),
                schema: None,
                validate: false,
                force: true,
            },
        );
        assert!(
            res.is_err(),
            "symlink output must be refused even with --force"
        );
        assert_eq!(
            std::fs::read_to_string(&real_target).unwrap(),
            "ORIGINAL=1\n"
        );

        // 2. Symlinked ancestor directory inside repo
        let outside_dir = temp.path().join("outside");
        std::fs::create_dir(&outside_dir).unwrap();
        let sym_dir = repo.join("linked_dir");
        std::os::unix::fs::symlink(&outside_dir, &sym_dir).unwrap();

        let nested_out = sym_dir.join(".env.local");
        let res2 = handle_export(
            &db_path,
            "java-app",
            "default",
            "pass",
            ExportOptions {
                format: ExportFormat::Env,
                output: Some(&nested_out),
                schema: None,
                validate: false,
                force: true,
            },
        );
        assert!(
            res2.is_err(),
            "symlinked ancestor directory inside repo must be refused even with --force"
        );
        assert!(!outside_dir.join(".env.local").exists());
    }
}

#[test]
fn test_export_refuses_tracked_file_even_with_force() {
    let temp = tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);

    let tracked_path = repo.join(".env.tracked");
    std::fs::write(&tracked_path, "TRACKED=old\n").unwrap();
    git_cmd(&repo, &["add", ".env.tracked"]);
    git_cmd(
        &repo,
        &[
            "-c",
            "user.name=Envault Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "track env file",
        ],
    );

    let db_path = temp.path().join("vault.db");
    let client = VaultClient::open(&db_path, "java-app", "default", "pass").unwrap();
    client.set("SECRET", "new_secret").unwrap();

    let res = handle_export(
        &db_path,
        "java-app",
        "default",
        "pass",
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&tracked_path),
            schema: None,
            validate: false,
            force: true,
        },
    );
    assert!(
        res.is_err(),
        "tracked file must be refused even when --force is true"
    );
    assert_eq!(
        std::fs::read_to_string(&tracked_path).unwrap(),
        "TRACKED=old\n"
    );
}

#[test]
fn test_export_untracked_requires_force_and_ignored_succeeds() {
    let temp = tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    std::fs::write(repo.join(".gitignore"), ".env.local\n").unwrap();

    let db_path = temp.path().join("vault.db");
    let client = VaultClient::open(&db_path, "java-app", "default", "pass").unwrap();
    client.set("TOKEN", "abc123").unwrap();

    // Untracked non-ignored fails without --force
    let untracked = repo.join(".env.untracked");
    let res_no_force = handle_export(
        &db_path,
        "java-app",
        "default",
        "pass",
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&untracked),
            schema: None,
            validate: false,
            force: false,
        },
    );
    assert!(res_no_force.is_err());
    assert!(!untracked.exists());

    // Untracked non-ignored succeeds with --force
    handle_export(
        &db_path,
        "java-app",
        "default",
        "pass",
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&untracked),
            schema: None,
            validate: false,
            force: true,
        },
    )
    .expect("--force should allow untracked non-ignored file");
    assert_eq!(
        std::fs::read_to_string(&untracked).unwrap(),
        "TOKEN=abc123\n"
    );

    // Ignored succeeds without --force
    let ignored = repo.join(".env.local");
    handle_export(
        &db_path,
        "java-app",
        "default",
        "pass",
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&ignored),
            schema: None,
            validate: false,
            force: false,
        },
    )
    .expect("gitignored path should succeed without --force");
    assert_eq!(std::fs::read_to_string(&ignored).unwrap(), "TOKEN=abc123\n");
}

#[test]
fn test_export_outside_git_repo_requires_force() {
    let temp = tempdir().unwrap();
    let outside = temp.path().join("non_repo");
    std::fs::create_dir(&outside).unwrap();
    let out_path = outside.join(".env.local");

    let db_path = temp.path().join("vault.db");
    let client = VaultClient::open(&db_path, "java-app", "default", "pass").unwrap();
    client.set("KEY", "val").unwrap();

    let res_no_force = handle_export(
        &db_path,
        "java-app",
        "default",
        "pass",
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&out_path),
            schema: None,
            validate: false,
            force: false,
        },
    );
    assert!(res_no_force.is_err());
    assert!(!out_path.exists());

    handle_export(
        &db_path,
        "java-app",
        "default",
        "pass",
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&out_path),
            schema: None,
            validate: false,
            force: true,
        },
    )
    .expect("--force should allow writing outside a git repo");
    assert_eq!(std::fs::read_to_string(&out_path).unwrap(), "KEY=val\n");
}

#[test]
fn test_export_validate_failure_preserves_existing_file() {
    let temp = tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    std::fs::write(repo.join(".gitignore"), ".env.local\n").unwrap();

    let out_path = repo.join(".env.local");
    std::fs::write(&out_path, "EXISTING=keep_me\n").unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(0o644)).unwrap();
    }

    let schema_path = repo.join(".env.schema");
    std::fs::write(&schema_path, "# @required\n# @type=port\nSERVER_PORT=\n").unwrap();

    let db_path = temp.path().join("vault.db");
    let client = VaultClient::open(&db_path, "java-app", "default", "pass").unwrap();
    client.set("SERVER_PORT", "invalid_port").unwrap();

    // Even with force=true, invalid schema must fail and leave existing file untouched
    let res = handle_export(
        &db_path,
        "java-app",
        "default",
        "pass",
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&out_path),
            schema: Some(&schema_path),
            validate: true,
            force: true,
        },
    );
    assert!(res.is_err());
    assert_eq!(
        std::fs::read_to_string(&out_path).unwrap(),
        "EXISTING=keep_me\n"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&out_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644, "failed validation must not alter file mode");
    }
}

#[test]
fn run_export_same_env() {
    let temp = tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    std::fs::write(repo.join(".gitignore"), ".env.local\n").unwrap();

    let schema_path = repo.join(".env.schema");
    std::fs::write(
        &schema_path,
        concat!(
            "# @required\n# @type=port\nSERVER_PORT=8080\n",
            "# @type=string\nAPP_NAME=\"Order Service\"\n",
            "# @required\n# @type=url\nSERVICE_URL=\n",
        ),
    )
    .unwrap();

    let db_path = temp.path().join("vault.db");
    let project = "java-service";
    let scope = "staging";
    let password = "strong-password";

    let client = VaultClient::open(&db_path, project, scope, password).unwrap();
    client.set("SERVER_PORT", "9091").unwrap();
    client
        .set("SERVICE_URL", "https://api.internal:8443/v1?a=1&b=2")
        .unwrap();
    client
        .set("EXTRA_MSG", "hello # world $USER \"quoted\"")
        .unwrap();

    // 1. Shared build_env_map
    let built_map =
        build_env_map(&db_path, project, scope, password, Some(&schema_path), true).unwrap();

    // 2. Export to .env.local and parse back via parse_env_line
    let out_path = repo.join(".env.local");
    handle_export(
        &db_path,
        project,
        scope,
        password,
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&out_path),
            schema: Some(&schema_path),
            validate: true,
            force: false,
        },
    )
    .unwrap();

    let exported_content = std::fs::read_to_string(&out_path).unwrap();
    let mut exported_map = BTreeMap::new();
    for line in exported_content.lines() {
        let (k, v) = parse_env_line(line).unwrap();
        exported_map.insert(k, v);
    }
    assert_eq!(built_map, exported_map);

    // 3. Run command with validate_schema=true and compare injected env vars
    #[cfg(unix)]
    {
        let dump_path = temp.path().join("run_dump.env");
        let script = format!(
            "printf 'APP_NAME=%s\\nEXTRA_MSG=%s\\nSERVER_PORT=%s\\nSERVICE_URL=%s\\n' \"$APP_NAME\" \"$EXTRA_MSG\" \"$SERVER_PORT\" \"$SERVICE_URL\" > {}",
            dump_path.display()
        );
        let code = handle_run_with_options(
            &db_path,
            project,
            scope,
            password,
            &["sh".to_string(), "-c".to_string(), script],
            Some(&schema_path),
            true,
        )
        .unwrap();
        assert_eq!(code, 0);

        let run_dump = std::fs::read_to_string(&dump_path).unwrap();
        let expected_from_built = format!(
            "APP_NAME={}\nEXTRA_MSG={}\nSERVER_PORT={}\nSERVICE_URL={}\n",
            built_map["APP_NAME"],
            built_map["EXTRA_MSG"],
            built_map["SERVER_PORT"],
            built_map["SERVICE_URL"]
        );
        assert_eq!(run_dump, expected_from_built);
    }
}

#[test]
fn test_export_rejects_invalid_keys_and_values_before_touching_disk() {
    let temp = tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    std::fs::write(repo.join(".gitignore"), ".env.local\n").unwrap();

    let out_path = repo.join(".env.local");
    let db_path = temp.path().join("vault.db");

    // Digit-start key
    {
        let db = temp.path().join("vault_digit.db");
        let c = VaultClient::open(&db, "p", "default", "pass").unwrap();
        c.set("1BAD_KEY", "ok").unwrap();
        let res = handle_export(
            &db,
            "p",
            "default",
            "pass",
            ExportOptions {
                format: ExportFormat::Env,
                output: Some(&out_path),
                schema: None,
                validate: false,
                force: true,
            },
        );
        assert!(res.is_err());
        assert!(!out_path.exists());
    }

    // Newline value
    {
        let c = VaultClient::open(&db_path, "p", "default", "pass").unwrap();
        c.set("GOOD_KEY", "line1\nINJECTED=evil").unwrap();
        let res = handle_export(
            &db_path,
            "p",
            "default",
            "pass",
            ExportOptions {
                format: ExportFormat::Env,
                output: Some(&out_path),
                schema: None,
                validate: false,
                force: true,
            },
        );
        assert!(res.is_err());
        assert!(!out_path.exists());
    }

    // Round-trip helper sanity for special characters
    for (k, v) in [
        ("SPACES", "hello world"),
        ("HASH", "a # b"),
        ("DOLLAR", "$FOO_${BAR}"),
        ("EQUALS", "a=b=c"),
        ("QUOTES", "a \"b\" 'c'"),
        (
            "SPRING_DATA_MONGODB_URI",
            "mongodb+srv://user:p@ss$1@cluster0.example.mongodb.net/mydb?retryWrites=true&w=majority",
        ),
    ] {
        let line = serialize_env_entry(k, v).unwrap();
        assert_eq!(
            parse_env_line(&line).unwrap(),
            (k.to_string(), v.to_string())
        );
    }
}

#[test]
fn test_export_validate_mongodb_uri_roundtrip() {
    let temp = tempdir().unwrap();
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    init_git_repo(&repo);
    std::fs::write(repo.join(".gitignore"), ".env.local\n").unwrap();

    let schema_path = repo.join(".env.schema");
    std::fs::write(
        &schema_path,
        "# @required @sensitive @type=mongodb\nSPRING_DATA_MONGODB_URI=\n",
    )
    .unwrap();

    let out_path = repo.join(".env.local");
    let db_path = temp.path().join("vault.db");
    let uri = "mongodb+srv://app_user:s3cr3t@cluster0.example.mongodb.net/prod?retryWrites=true&w=majority";

    let client = VaultClient::open(&db_path, "mongo-app", "default", "pass").unwrap();
    client.set("SPRING_DATA_MONGODB_URI", uri).unwrap();

    handle_export(
        &db_path,
        "mongo-app",
        "default",
        "pass",
        ExportOptions {
            format: ExportFormat::Env,
            output: Some(&out_path),
            schema: Some(&schema_path),
            validate: true,
            force: false,
        },
    )
    .expect("valid @type=mongodb URI should export cleanly");

    let exported = std::fs::read_to_string(&out_path).unwrap();
    let line = exported.trim_end();
    assert_eq!(
        parse_env_line(line).unwrap(),
        ("SPRING_DATA_MONGODB_URI".to_string(), uri.to_string())
    );
}
