use std::path::PathBuf;

use envault::cli::vscode::{
    EXTENSIONS_JSON_TEMPLATE, InitAction, InitActionKind, LAUNCH_JSON_TEMPLATE,
    SETTINGS_JSON_TEMPLATE, TASKS_JSON_TEMPLATE, handle_vscode_init, vscode_template_files,
};
use envault::java::{
    JavaSource, evaluate_java_check, extract_java_spec_version_from_output,
    find_java_executable_from_home, handle_java_check, is_java_project_supported,
    is_java_version_supported, parse_java_major_version, scan_spring_placeholders,
};
use tempfile::tempdir;

#[test]
fn test_parse_java_major_version_integration() {
    assert_eq!(parse_java_major_version("1.8"), Some(8));
    assert_eq!(parse_java_major_version("1.8.0_412"), Some(8));
    assert_eq!(parse_java_major_version("17"), Some(17));
    assert_eq!(parse_java_major_version("17.0.12"), Some(17));
    assert_eq!(parse_java_major_version("21"), Some(21));
    assert_eq!(parse_java_major_version("21.0.5"), Some(21));
    assert_eq!(parse_java_major_version("25.0.3"), Some(25));
    assert_eq!(parse_java_major_version("25-ea"), Some(25));
    assert_eq!(parse_java_major_version(""), None);
    assert_eq!(parse_java_major_version("not-a-version"), None);

    assert!(!is_java_project_supported(8));
    assert!(!is_java_project_supported(16));
    assert!(is_java_project_supported(17));
    assert!(is_java_project_supported(21));
    assert!(is_java_version_supported(21, 21));
    assert!(!is_java_version_supported(17, 21));
}

#[test]
fn test_extract_java_spec_version_from_output_integration() {
    let stderr = "\
Picked up JAVA_TOOL_OPTIONS: -XX:+UseG1GC -Djava.specification.version=1.8
Property settings:
    file.encoding = UTF-8
    java.specification.version = 17
    java.vendor = Eclipse Adoptium
";
    assert_eq!(
        extract_java_spec_version_from_output(stderr),
        Some("17".to_string())
    );

    let legacy = "    java.specification.version = 1.8\n";
    assert_eq!(
        extract_java_spec_version_from_output(legacy),
        Some("1.8".to_string())
    );

    let stub = "The operation couldn’t be completed. Unable to locate a Java Runtime.\n";
    assert_eq!(extract_java_spec_version_from_output(stub), None);
}

#[test]
fn test_find_java_executable_from_home_integration() {
    let temp = tempdir().unwrap();
    let bin = temp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let exe_name = if cfg!(windows) { "java.exe" } else { "java" };
    let java_bin = bin.join(exe_name);
    std::fs::write(&java_bin, "").unwrap();

    let (exe, src) = find_java_executable_from_home(Some(temp.path().as_os_str()));
    assert_eq!(exe, java_bin);
    assert_eq!(src, JavaSource::JavaHome);
}

#[test]
fn test_scan_spring_placeholders_filters_and_preserves_jdbc_defaults() {
    let temp = tempdir().unwrap();
    let res_dir = temp.path().join("src/main/resources");
    let cfg_dir = temp.path().join("config");
    std::fs::create_dir_all(&res_dir).unwrap();
    std::fs::create_dir_all(&cfg_dir).unwrap();

    std::fs::write(
        res_dir.join("application.properties"),
        "\
! comment ${SHOULD_IGNORE}
# comment ${ALSO_IGNORED}
spring.datasource.url=${DB_URL:jdbc:postgresql://localhost:5432/app}
spring.datasource.password=${DB_PASSWORD}
server.port=${server.port:8080}
app.uuid=${random.uuid}
env.path=${PATH}
env.home=${HOME}
env.user=${USER}
env.pwd=${PWD}
env.java=${JAVA_HOME}
env.pid=${PID}
env.tmp=${TMPDIR}
env.shell=${SHELL}
env.lang=${LANG}
env.term=${TERM}
",
    )
    .unwrap();

    std::fs::write(
        cfg_dir.join("application.yaml"),
        "\
spring:
  redis:
    url: ${REDIS_URL:redis://localhost:6379}
  custom:
    lower: ${lower_case_token:fallback}
",
    )
    .unwrap();

    let placeholders = scan_spring_placeholders(temp.path()).unwrap();
    assert_eq!(placeholders.len(), 3);

    assert_eq!(placeholders[0].name, "DB_URL");
    assert_eq!(
        placeholders[0].default_value.as_deref(),
        Some("jdbc:postgresql://localhost:5432/app")
    );
    assert_eq!(
        placeholders[0].file,
        PathBuf::from("src/main/resources/application.properties")
    );
    assert_eq!(placeholders[0].line, 3);

    assert_eq!(placeholders[1].name, "DB_PASSWORD");
    assert_eq!(placeholders[1].default_value, None);
    assert_eq!(placeholders[1].line, 4);

    assert_eq!(placeholders[2].name, "REDIS_URL");
    assert_eq!(
        placeholders[2].default_value.as_deref(),
        Some("redis://localhost:6379")
    );
    assert_eq!(
        placeholders[2].file,
        PathBuf::from("config/application.yaml")
    );
    assert_eq!(placeholders[2].line, 3);
}

#[test]
fn test_handle_java_check_advisory_mode_never_fails() {
    let temp = tempdir().unwrap();
    // Advisory mode (`min_version: None`) must always succeed even on an empty directory
    // or on hosts without a JDK installed.
    let ok = handle_java_check(temp.path(), None).unwrap();
    assert!(ok);
    assert!(evaluate_java_check(None, None));
    assert!(!evaluate_java_check(None, Some(17)));
}

#[test]
fn test_vscode_init_create_if_absent_and_jsonc_preservation() {
    let temp = tempdir().unwrap();
    let vscode_dir = temp.path().join(".vscode");
    std::fs::create_dir_all(&vscode_dir).unwrap();

    let custom_launch = "// keep my comments and trailing commas\n{\n  \"version\": \"0.2.0\",\n  \"configurations\": [\n    {\n      \"type\": \"java\",\n      \"name\": \"Custom\",\n    },\n  ],\n}\n";
    std::fs::write(vscode_dir.join("launch.json"), custom_launch).unwrap();

    let actions = handle_vscode_init(temp.path(), false).unwrap();
    assert_eq!(
        actions,
        vec![
            InitAction {
                path: PathBuf::from(".vscode/extensions.json"),
                kind: InitActionKind::Created,
                note: None,
            },
            InitAction {
                path: PathBuf::from(".vscode/launch.json"),
                kind: InitActionKind::SkippedExisting,
                note: Some(LAUNCH_JSON_TEMPLATE.to_string()),
            },
            InitAction {
                path: PathBuf::from(".vscode/tasks.json"),
                kind: InitActionKind::Created,
                note: None,
            },
            InitAction {
                path: PathBuf::from(".vscode/settings.json"),
                kind: InitActionKind::Created,
                note: None,
            },
            InitAction {
                path: PathBuf::from(".gitignore"),
                kind: InitActionKind::UpdatedGitignore,
                note: Some(".env.local, .env.*.local".to_string()),
            },
        ]
    );

    // Existing JSONC must remain byte-for-byte untouched
    assert_eq!(
        std::fs::read_to_string(vscode_dir.join("launch.json")).unwrap(),
        custom_launch
    );
    assert_eq!(
        std::fs::read_to_string(vscode_dir.join("extensions.json")).unwrap(),
        EXTENSIONS_JSON_TEMPLATE
    );
    assert_eq!(
        std::fs::read_to_string(vscode_dir.join("tasks.json")).unwrap(),
        TASKS_JSON_TEMPLATE
    );
    assert_eq!(
        std::fs::read_to_string(vscode_dir.join("settings.json")).unwrap(),
        SETTINGS_JSON_TEMPLATE
    );
}

#[test]
fn test_vscode_init_dry_run_writes_nothing() {
    let temp = tempdir().unwrap();
    let gitignore = temp.path().join(".gitignore");
    std::fs::write(&gitignore, "build/\n.env.local").unwrap();

    // Dry run must leave disk untouched
    let dry_actions = handle_vscode_init(temp.path(), true).unwrap();
    assert_eq!(dry_actions.len(), 5);
    assert_eq!(dry_actions[4].kind, InitActionKind::UpdatedGitignore);
    assert_eq!(
        dry_actions[4].note.as_deref(),
        Some(".env.*.local"),
        "only the missing .env.*.local pattern should be planned"
    );
    assert!(!temp.path().join(".vscode").exists());
    assert_eq!(
        std::fs::read_to_string(&gitignore).unwrap(),
        "build/\n.env.local"
    );

    // Real run creates .vscode/* and appends missing .env.*.local cleanly after a newline
    let real_actions = handle_vscode_init(temp.path(), false).unwrap();
    assert_eq!(real_actions, dry_actions);
    assert_eq!(
        std::fs::read_to_string(&gitignore).unwrap(),
        "build/\n.env.local\n.env.*.local\n"
    );

    // Second run is fully idempotent
    let second_actions = handle_vscode_init(temp.path(), false).unwrap();
    assert!(
        second_actions
            .iter()
            .take(4)
            .all(|a| a.kind == InitActionKind::SkippedExisting)
    );
    assert_eq!(
        second_actions[4].kind,
        InitActionKind::GitignoreAlreadyConfigured
    );
}

#[test]
fn test_vscode_init_scaffold_noninterference() {
    let without_schema = tempdir().unwrap();
    let with_schema = tempdir().unwrap();

    let schema = "# @required\n# @type=jdbc\nSPRING_DATASOURCE_URL=\n";
    std::fs::write(with_schema.path().join(".env.schema"), schema).unwrap();

    let a1 = handle_vscode_init(without_schema.path(), false).unwrap();
    let a2 = handle_vscode_init(with_schema.path(), false).unwrap();
    assert_eq!(a1, a2);

    for (rel, expected) in vscode_template_files() {
        assert_eq!(
            std::fs::read_to_string(without_schema.path().join(rel)).unwrap(),
            expected
        );
        assert_eq!(
            std::fs::read_to_string(with_schema.path().join(rel)).unwrap(),
            expected
        );
    }

    assert!(!without_schema.path().join(".env.schema").exists());
    assert_eq!(
        std::fs::read_to_string(with_schema.path().join(".env.schema")).unwrap(),
        schema
    );
}

#[test]
fn test_scan_spring_placeholders_mongodb_default_preserved() {
    let temp = tempdir().unwrap();
    let resources = temp.path().join("src").join("main").join("resources");
    std::fs::create_dir_all(&resources).unwrap();
    std::fs::write(
        resources.join("application.properties"),
        "spring.data.mongodb.uri=${SPRING_DATA_MONGODB_URI:mongodb://localhost:27017/mydb}\n",
    )
    .unwrap();

    let found = scan_spring_placeholders(temp.path()).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "SPRING_DATA_MONGODB_URI");
    assert_eq!(
        found[0].default_value.as_deref(),
        Some("mongodb://localhost:27017/mydb")
    );
}
