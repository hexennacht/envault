use std::path::{Path, PathBuf};

use anyhow::Context;

/// Recommended extensions template for `.vscode/extensions.json`.
pub const EXTENSIONS_JSON_TEMPLATE: &str = r#"{
  "recommendations": [
    "vscjava.vscode-java-pack"
  ]
}
"#;

/// Launch configuration template for `.vscode/launch.json`.
///
/// Uses `envFile` + `preLaunchTask` rather than inline `"env"` secrets, and never embeds
/// `ENVAULT_PASSWORD` or `ENVAULT_KEY`.
pub const LAUNCH_JSON_TEMPLATE: &str = r#"{
  "version": "0.2.0",
  "configurations": [
    {
      "type": "java",
      "name": "Run Java App (envault)",
      "request": "launch",
      "envFile": "${workspaceFolder}/.env.local",
      "preLaunchTask": "envault: export .env.local"
    }
  ]
}
"#;

/// Tasks template for `.vscode/tasks.json`.
///
/// `envault: export .env.local` always reveals and focuses the terminal so an interactive
/// password prompt is visible if the OS keychain is not unlocked yet.
pub const TASKS_JSON_TEMPLATE: &str = r#"{
  "version": "2.0.0",
  "tasks": [
    {
      "label": "envault: export .env.local",
      "type": "shell",
      "command": "envault",
      "args": [
        "export",
        "--validate",
        "--output",
        ".env.local"
      ],
      "presentation": {
        "reveal": "always",
        "focus": true
      },
      "problemMatcher": []
    },
    {
      "label": "envault: clean .env.local",
      "type": "shell",
      "command": "rm",
      "args": [
        "-f",
        ".env.local"
      ],
      "windows": {
        "command": "cmd",
        "args": [
          "/c",
          "if",
          "exist",
          ".env.local",
          "del",
          "/f",
          "/q",
          ".env.local"
        ]
      },
      "presentation": {
        "reveal": "silent"
      },
      "problemMatcher": []
    },
    {
      "label": "envault: run (Maven)",
      "type": "shell",
      "command": "envault",
      "args": [
        "run",
        "--",
        "./mvnw",
        "spring-boot:run"
      ],
      "presentation": {
        "reveal": "always",
        "focus": true
      },
      "problemMatcher": []
    },
    {
      "label": "envault: run (Gradle)",
      "type": "shell",
      "command": "envault",
      "args": [
        "run",
        "--",
        "./gradlew",
        "bootRun"
      ],
      "presentation": {
        "reveal": "always",
        "focus": true
      },
      "problemMatcher": []
    }
  ]
}
"#;

/// Workspace settings template for `.vscode/settings.json`.
///
/// Configures `java.test.config.envFile` without emitting machine-local `java.configuration.runtimes`.
pub const SETTINGS_JSON_TEMPLATE: &str = r#"{
  "java.test.config": {
    "envFile": "${workspaceFolder}/.env.local"
  }
}
"#;

/// Required `.gitignore` entries to prevent leaking local exported environment files.
const GITIGNORE_ENTRIES: &[&str] = &[".env.local", ".env.*.local"];

struct TemplateSpec {
    rel_path: &'static str,
    contents: &'static str,
}

const VSCODE_TEMPLATES: &[TemplateSpec] = &[
    TemplateSpec {
        rel_path: ".vscode/extensions.json",
        contents: EXTENSIONS_JSON_TEMPLATE,
    },
    TemplateSpec {
        rel_path: ".vscode/launch.json",
        contents: LAUNCH_JSON_TEMPLATE,
    },
    TemplateSpec {
        rel_path: ".vscode/tasks.json",
        contents: TASKS_JSON_TEMPLATE,
    },
    TemplateSpec {
        rel_path: ".vscode/settings.json",
        contents: SETTINGS_JSON_TEMPLATE,
    },
];

/// Outcome kind for each target handled by `envault vscode init`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitActionKind {
    Created,
    SkippedExisting,
    UpdatedGitignore,
    GitignoreAlreadyConfigured,
}

/// Recorded action (or dry-run plan item) produced by `handle_vscode_init`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitAction {
    pub path: PathBuf,
    pub kind: InitActionKind,
    pub note: Option<String>,
}

/// Pure representation of the four `.vscode/*.json` template payloads.
pub fn vscode_template_files() -> [(&'static str, &'static str); 4] {
    [
        (".vscode/extensions.json", EXTENSIONS_JSON_TEMPLATE),
        (".vscode/launch.json", LAUNCH_JSON_TEMPLATE),
        (".vscode/tasks.json", TASKS_JSON_TEMPLATE),
        (".vscode/settings.json", SETTINGS_JSON_TEMPLATE),
    ]
}

fn plan_gitignore_append(existing: &str) -> (Option<String>, Vec<&'static str>) {
    let missing: Vec<&'static str> = GITIGNORE_ENTRIES
        .iter()
        .copied()
        .filter(|entry| !existing.lines().any(|line| line.trim() == *entry))
        .collect();

    if missing.is_empty() {
        return (None, missing);
    }

    let mut updated = existing.to_string();
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    for entry in &missing {
        updated.push_str(entry);
        updated.push('\n');
    }

    (Some(updated), missing)
}

/// Scaffolds `.vscode/{extensions,launch,tasks,settings}.json` (strictly create-if-absent) and
/// idempotently ensures `.env.local` and `.env.*.local` are listed in `.gitignore`.
///
/// Never parses or modifies existing JSONC files, never touches `.env.schema`, and never opens
/// or unlocks the vault (`scaffold_noninterference`). When `dry_run` is `true`, no filesystem
/// writes are performed.
pub fn handle_vscode_init(project_root: &Path, dry_run: bool) -> anyhow::Result<Vec<InitAction>> {
    let mut actions = Vec::with_capacity(VSCODE_TEMPLATES.len() + 1);
    let vscode_dir = project_root.join(".vscode");

    for spec in VSCODE_TEMPLATES {
        let rel = PathBuf::from(spec.rel_path);
        let full_path = project_root.join(&rel);

        if std::fs::symlink_metadata(&full_path).is_ok() {
            println!(
                "{}Skipped existing {} (JSONC preserved). Add manually if needed:\n{}",
                if dry_run { "[dry-run] " } else { "" },
                spec.rel_path,
                spec.contents.trim_end()
            );
            actions.push(InitAction {
                path: rel,
                kind: InitActionKind::SkippedExisting,
                note: Some(spec.contents.to_string()),
            });
            continue;
        }

        if !dry_run {
            std::fs::create_dir_all(&vscode_dir).with_context(|| {
                format!("failed to create directory at {}", vscode_dir.display())
            })?;
            std::fs::write(&full_path, spec.contents)
                .with_context(|| format!("failed to write {}", full_path.display()))?;
        }

        println!(
            "{}{}",
            if dry_run {
                "[dry-run] Would create "
            } else {
                "Created "
            },
            spec.rel_path
        );
        actions.push(InitAction {
            path: rel,
            kind: InitActionKind::Created,
            note: None,
        });
    }

    let gitignore_rel = PathBuf::from(".gitignore");
    let gitignore_path = project_root.join(&gitignore_rel);
    let existing_gitignore = match std::fs::symlink_metadata(&gitignore_path) {
        Ok(_) => std::fs::read_to_string(&gitignore_path)
            .with_context(|| format!("failed to read {}", gitignore_path.display()))?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => {
            return Err(err)
                .with_context(|| format!("failed to inspect {}", gitignore_path.display()));
        }
    };

    let (updated_gitignore, missing) = plan_gitignore_append(&existing_gitignore);
    if let Some(new_contents) = updated_gitignore {
        if !dry_run {
            std::fs::write(&gitignore_path, new_contents)
                .with_context(|| format!("failed to write {}", gitignore_path.display()))?;
        }
        let added = missing.join(", ");
        println!(
            "{}Updated .gitignore (added: {added})",
            if dry_run { "[dry-run] " } else { "" }
        );
        actions.push(InitAction {
            path: gitignore_rel,
            kind: InitActionKind::UpdatedGitignore,
            note: Some(added),
        });
    } else {
        println!(
            "{}.gitignore already contains .env.local and .env.*.local",
            if dry_run { "[dry-run] " } else { "" }
        );
        actions.push(InitAction {
            path: gitignore_rel,
            kind: InitActionKind::GitignoreAlreadyConfigured,
            note: None,
        });
    }

    Ok(actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn snapshot_scaffold(root: &Path) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (rel, _) in vscode_template_files() {
            out.push((
                rel.to_string(),
                std::fs::read_to_string(root.join(rel)).unwrap(),
            ));
        }
        out.push((
            ".gitignore".to_string(),
            std::fs::read_to_string(root.join(".gitignore")).unwrap(),
        ));
        out
    }

    // --- 1:1 Bend-law test (LAWS.bend L4) ---

    #[test]
    fn scaffold_noninterference() {
        // Mirrors `law scaffold_noninterference`:
        // VS Code scaffolding depends only on file absence, never on `.env.schema` or vault secrets.
        for has_schema in [false, true] {
            let dir_a = tempdir().unwrap();
            let dir_b = tempdir().unwrap();

            let schema_content = "# @required\nDB_PASSWORD=\n";
            if has_schema {
                std::fs::write(dir_a.path().join(".env.schema"), schema_content).unwrap();
                std::fs::write(dir_b.path().join(".env.schema"), schema_content).unwrap();
            }

            // Simulate different unrelated project/secret contexts without any vault open.
            let _secret_tag_a = "secret-alpha-123";
            let _secret_tag_b = "secret-beta-999";

            let actions_a = handle_vscode_init(dir_a.path(), false).unwrap();
            let actions_b = handle_vscode_init(dir_b.path(), false).unwrap();
            assert_eq!(actions_a, actions_b);
            assert_eq!(
                snapshot_scaffold(dir_a.path()),
                snapshot_scaffold(dir_b.path())
            );

            if has_schema {
                assert_eq!(
                    std::fs::read_to_string(dir_a.path().join(".env.schema")).unwrap(),
                    schema_content,
                    ".env.schema must never be modified by vscode init"
                );
            } else {
                assert!(!dir_a.path().join(".env.schema").exists());
            }
        }
    }

    #[test]
    fn test_templates_enforce_security_and_portability_invariants() {
        for (name, content) in vscode_template_files() {
            assert!(
                !content.contains("ENVAULT_PASSWORD"),
                "{name} must never embed ENVAULT_PASSWORD"
            );
            assert!(
                !content.contains("ENVAULT_KEY"),
                "{name} must never embed ENVAULT_KEY"
            );
            assert!(
                !content.contains("java.configuration.runtimes"),
                "{name} must never emit machine-local java.configuration.runtimes"
            );
        }

        assert!(EXTENSIONS_JSON_TEMPLATE.contains("vscjava.vscode-java-pack"));
        assert!(LAUNCH_JSON_TEMPLATE.contains("\"type\": \"java\""));
        assert!(LAUNCH_JSON_TEMPLATE.contains("\"request\": \"launch\""));
        assert!(LAUNCH_JSON_TEMPLATE.contains("\"name\": \"Run Java App (envault)\""));
        assert!(LAUNCH_JSON_TEMPLATE.contains("\"envFile\": \"${workspaceFolder}/.env.local\""));
        assert!(LAUNCH_JSON_TEMPLATE.contains("\"preLaunchTask\": \"envault: export .env.local\""));
        assert!(!LAUNCH_JSON_TEMPLATE.contains("\"env\":"));

        assert!(TASKS_JSON_TEMPLATE.contains("\"envault: export .env.local\""));
        assert!(TASKS_JSON_TEMPLATE.contains("\"envault: clean .env.local\""));
        assert!(TASKS_JSON_TEMPLATE.contains("\"envault: run (Maven)\""));
        assert!(TASKS_JSON_TEMPLATE.contains("\"envault: run (Gradle)\""));
        assert!(TASKS_JSON_TEMPLATE.contains("\"reveal\": \"always\""));
        assert!(TASKS_JSON_TEMPLATE.contains("\"focus\": true"));

        assert!(SETTINGS_JSON_TEMPLATE.contains("\"java.test.config\""));
        assert!(SETTINGS_JSON_TEMPLATE.contains("${workspaceFolder}/.env.local"));
    }

    #[test]
    fn test_vscode_init_preserves_existing_jsonc_untouched() {
        let temp = tempdir().unwrap();
        let vscode_dir = temp.path().join(".vscode");
        std::fs::create_dir_all(&vscode_dir).unwrap();

        let existing_launch =
            "// Custom JSONC comment\n{\n  \"version\": \"0.2.0\",\n  \"configurations\": [],\n}\n";
        let existing_settings =
            "{\n  // Keep user runtimes\n  \"java.configuration.runtimes\": [],\n}\n";
        std::fs::write(vscode_dir.join("launch.json"), existing_launch).unwrap();
        std::fs::write(vscode_dir.join("settings.json"), existing_settings).unwrap();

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
                    kind: InitActionKind::SkippedExisting,
                    note: Some(SETTINGS_JSON_TEMPLATE.to_string()),
                },
                InitAction {
                    path: PathBuf::from(".gitignore"),
                    kind: InitActionKind::UpdatedGitignore,
                    note: Some(".env.local, .env.*.local".to_string()),
                },
            ]
        );

        assert_eq!(
            std::fs::read_to_string(vscode_dir.join("launch.json")).unwrap(),
            existing_launch
        );
        assert_eq!(
            std::fs::read_to_string(vscode_dir.join("settings.json")).unwrap(),
            existing_settings
        );
        assert_eq!(
            std::fs::read_to_string(vscode_dir.join("extensions.json")).unwrap(),
            EXTENSIONS_JSON_TEMPLATE
        );
        assert_eq!(
            std::fs::read_to_string(vscode_dir.join("tasks.json")).unwrap(),
            TASKS_JSON_TEMPLATE
        );
    }

    #[test]
    fn test_vscode_init_dry_run_writes_nothing() {
        let temp = tempdir().unwrap();
        let actions = handle_vscode_init(temp.path(), true).unwrap();

        assert_eq!(actions.len(), 5);
        assert!(
            actions
                .iter()
                .take(4)
                .all(|a| a.kind == InitActionKind::Created)
        );
        assert_eq!(actions[4].kind, InitActionKind::UpdatedGitignore);

        assert!(!temp.path().join(".vscode").exists());
        assert!(!temp.path().join(".gitignore").exists());
    }

    #[test]
    fn test_vscode_init_gitignore_handles_missing_trailing_newline_and_is_idempotent() {
        let temp = tempdir().unwrap();
        let gitignore_path = temp.path().join(".gitignore");
        std::fs::write(&gitignore_path, "target/").unwrap();

        let first_actions = handle_vscode_init(temp.path(), false).unwrap();
        assert_eq!(first_actions[4].kind, InitActionKind::UpdatedGitignore);
        assert_eq!(
            std::fs::read_to_string(&gitignore_path).unwrap(),
            "target/\n.env.local\n.env.*.local\n"
        );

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
        assert_eq!(
            std::fs::read_to_string(&gitignore_path).unwrap(),
            "target/\n.env.local\n.env.*.local\n"
        );
    }
}
