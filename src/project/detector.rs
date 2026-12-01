use anyhow::Result;
use std::path::{Path, PathBuf};

/// The sentinel directory/file that pins a project namespace explicitly.
pub const ENVAULT_MARKER: &str = ".envault";

/// Build markers that identify a project root, in no particular order.
///
/// Detection walks ancestors bottom-up, so marker order inside this list does
/// not influence the result: the closest ancestor that holds any marker wins
/// (see [`detect_project`]).
pub const MARKERS: &[&str] = &[
    "Cargo.toml",
    "package.json",
    "go.mod",
    ENVAULT_MARKER,
    "pom.xml",
    "settings.gradle.kts",
    "settings.gradle",
    "build.gradle.kts",
    "build.gradle",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInfo {
    pub root: PathBuf,
    pub name: String,
    /// The marker file that decided the root, or `None` for the fallback case.
    pub marker: Option<String>,
}

/// Detects the project root for `start_dir` in two passes (LAWS.bend `L1`).
///
/// Pass 1 walks `start.ancestors()` bottom-up and returns the closest ancestor
/// that contains `.envault`. Pass 2 walks the same chain and returns the closest
/// ancestor that contains any build marker. A `.envault` ancestor therefore wins
/// over a nearer build marker, which keeps a shared vault namespace stable in
/// polyglot monorepos.
pub fn detect_project(start_dir: &Path) -> Result<ProjectInfo> {
    let start_dir_buf;
    let start: &Path = if start_dir.is_relative() {
        start_dir_buf = match std::env::current_dir() {
            Ok(cwd) => {
                if start_dir == Path::new(".") || start_dir.as_os_str().is_empty() {
                    cwd
                } else {
                    cwd.join(start_dir)
                }
            }
            Err(_) => start_dir.to_path_buf(),
        };
        &start_dir_buf
    } else {
        start_dir
    };

    // Pass 1: the closest `.envault` ancestor wins over any nearer build marker.
    if let Some((dir, marker)) = find_marker(start, &[ENVAULT_MARKER]) {
        return Ok(ProjectInfo {
            root: dir.to_path_buf(),
            name: extract_project_name(dir),
            marker: Some(marker.to_string()),
        });
    }

    // Pass 2: fall back to the closest ancestor that holds a build marker.
    if let Some((dir, marker)) = find_marker(start, MARKERS) {
        return Ok(ProjectInfo {
            root: dir.to_path_buf(),
            name: extract_project_name(dir),
            marker: Some(marker.to_string()),
        });
    }

    Ok(ProjectInfo {
        root: start_dir.to_path_buf(),
        name: extract_project_name(start_dir),
        marker: None,
    })
}

/// Walks `start` and its ancestors bottom-up and returns the first directory
/// that contains one of `markers`, together with the matched marker name.
fn find_marker<'a>(start: &'a Path, markers: &[&'static str]) -> Option<(&'a Path, &'static str)> {
    for dir in start.ancestors() {
        if dir.as_os_str().is_empty() {
            continue;
        }

        for marker in markers {
            if dir.join(marker).exists() {
                return Some((dir, *marker));
            }
        }
    }

    None
}

/// Alias for [`detect_project`] matching SPEC §13.1 testing plan.
pub fn detect(start_dir: &Path) -> Result<ProjectInfo> {
    detect_project(start_dir)
}

fn extract_project_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            path.canonicalize().ok().and_then(|p| {
                p.file_name()
                    .and_then(|name| name.to_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
            })
        })
        .unwrap_or_else(|| {
            let s = path.to_string_lossy();
            if s.is_empty() {
                "unknown".to_string()
            } else {
                s.into_owned()
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    /// Creates `dir` and every missing parent, then writes `markers` into it.
    fn make_dir_with_markers(dir: &Path, markers: &[&str]) -> Result<()> {
        fs::create_dir_all(dir)?;
        for marker in markers {
            fs::write(dir.join(marker), "")?;
        }
        Ok(())
    }

    // --- L1: 1:1 Bend-law tests ---

    /// LAWS.bend `L1` `envault_ancestor_wins`: a `.envault` ancestor beats a
    /// nearer build marker.
    #[test]
    fn envault_ancestor_wins() -> Result<()> {
        let temp = tempdir()?;
        let root = temp.path().join("root");
        let backend = root.join("backend");
        let src = backend.join("src");

        make_dir_with_markers(&root, &[".envault"])?;
        make_dir_with_markers(&backend, &["pom.xml"])?;
        fs::create_dir_all(&src)?;

        let info = detect_project(&src)?;
        assert_eq!(info.root, root);
        assert_eq!(info.name, "root");
        assert_eq!(info.marker, Some(".envault".to_string()));
        Ok(())
    }

    /// LAWS.bend `L1` `detect_closest_build_when_no_envault`: without any
    /// `.envault`, the closest build marker decides the root.
    #[test]
    fn detect_closest_build_when_no_envault() -> Result<()> {
        let temp = tempdir()?;
        let root = temp.path().join("monorepo");
        let backend = root.join("backend");
        let src = backend.join("src");

        make_dir_with_markers(&root, &["package.json"])?;
        make_dir_with_markers(&backend, &["pom.xml"])?;
        fs::create_dir_all(&src)?;

        let info = detect_project(&src)?;
        assert_eq!(info.root, backend);
        assert_eq!(info.name, "backend");
        assert_eq!(info.marker, Some("pom.xml".to_string()));
        Ok(())
    }

    // --- Java build markers ---

    #[test]
    fn detect_maven_project_from_pom_xml() -> Result<()> {
        let temp = tempdir()?;
        let project_dir = temp.path().join("my-maven-app");
        let deep_dir = project_dir.join("src").join("main").join("java");
        make_dir_with_markers(&project_dir, &["pom.xml"])?;
        fs::create_dir_all(&deep_dir)?;

        let info = detect_project(&deep_dir)?;
        assert_eq!(info.root, project_dir);
        assert_eq!(info.name, "my-maven-app");
        assert_eq!(info.marker, Some("pom.xml".to_string()));
        Ok(())
    }

    #[test]
    fn detect_gradle_groovy_project() -> Result<()> {
        let temp = tempdir()?;
        let project_dir = temp.path().join("my-gradle-app");
        let deep_dir = project_dir.join("src").join("main").join("java");
        make_dir_with_markers(&project_dir, &["build.gradle"])?;
        fs::create_dir_all(&deep_dir)?;

        let info = detect_project(&deep_dir)?;
        assert_eq!(info.root, project_dir);
        assert_eq!(info.marker, Some("build.gradle".to_string()));
        Ok(())
    }

    #[test]
    fn detect_gradle_kotlin_project() -> Result<()> {
        let temp = tempdir()?;
        let project_dir = temp.path().join("my-gradle-kts-app");
        let deep_dir = project_dir.join("src").join("main").join("kotlin");
        make_dir_with_markers(&project_dir, &["build.gradle.kts"])?;
        fs::create_dir_all(&deep_dir)?;

        let info = detect_project(&deep_dir)?;
        assert_eq!(info.root, project_dir);
        assert_eq!(info.marker, Some("build.gradle.kts".to_string()));
        Ok(())
    }

    #[test]
    fn detect_multi_module_gradle_settings() -> Result<()> {
        let temp = tempdir()?;
        let root = temp.path().join("multi-module");
        let service = root.join("service");
        let deep_dir = service.join("src").join("main").join("java");

        make_dir_with_markers(&root, &["settings.gradle.kts"])?;
        make_dir_with_markers(&service, &["build.gradle.kts"])?;
        fs::create_dir_all(&deep_dir)?;

        // No `.envault` anywhere, so the closest build marker (the submodule) wins.
        let info = detect_project(&deep_dir)?;
        assert_eq!(info.root, service);
        assert_eq!(info.marker, Some("build.gradle.kts".to_string()));

        // A root `.envault` pins the shared multi-module namespace instead.
        make_dir_with_markers(&root, &[".envault"])?;
        let info = detect_project(&deep_dir)?;
        assert_eq!(info.root, root);
        assert_eq!(info.marker, Some(".envault".to_string()));
        Ok(())
    }

    #[test]
    fn detect_multi_module_gradle_root_when_cwd_is_root() -> Result<()> {
        let temp = tempdir()?;
        let root = temp.path().join("gradle-root");
        make_dir_with_markers(&root, &["settings.gradle", "build.gradle"])?;

        let info = detect_project(&root)?;
        assert_eq!(info.root, root);
        assert!(matches!(
            info.marker.as_deref(),
            Some("settings.gradle") | Some("build.gradle")
        ));
        Ok(())
    }

    // --- Existing marker coverage ---

    #[test]
    fn test_detect_cargo_toml_in_start_dir() -> Result<()> {
        let temp = tempdir()?;
        let project_dir = temp.path().join("my-rust-project");
        fs::create_dir(&project_dir)?;
        fs::write(
            project_dir.join("Cargo.toml"),
            "[package]\nname = \"my-rust-project\"",
        )?;

        let info = detect_project(&project_dir)?;
        assert_eq!(info.root, project_dir);
        assert_eq!(info.name, "my-rust-project");
        assert_eq!(info.marker, Some("Cargo.toml".to_string()));
        Ok(())
    }

    #[test]
    fn test_detect_nested_traversal_cargo_toml() -> Result<()> {
        let temp = tempdir()?;
        let project_dir = temp.path().join("my-workspace-app");
        let deep_dir = project_dir.join("src").join("nested").join("deep");
        fs::create_dir_all(&deep_dir)?;
        fs::write(project_dir.join("Cargo.toml"), "")?;

        let info = detect_project(&deep_dir)?;
        assert_eq!(info.root, project_dir);
        assert_eq!(info.name, "my-workspace-app");
        Ok(())
    }

    #[test]
    fn test_detect_package_json() -> Result<()> {
        let temp = tempdir()?;
        let project_dir = temp.path().join("my-node-app");
        let nested_dir = project_dir.join("packages").join("frontend");
        fs::create_dir_all(&nested_dir)?;
        fs::write(project_dir.join("package.json"), "{}")?;

        let info = detect_project(&nested_dir)?;
        assert_eq!(info.root, project_dir);
        assert_eq!(info.name, "my-node-app");
        Ok(())
    }

    #[test]
    fn test_detect_go_mod() -> Result<()> {
        let temp = tempdir()?;
        let project_dir = temp.path().join("my-go-service");
        let nested_dir = project_dir.join("cmd").join("server");
        fs::create_dir_all(&nested_dir)?;
        fs::write(project_dir.join("go.mod"), "module my-go-service")?;

        let info = detect_project(&nested_dir)?;
        assert_eq!(info.root, project_dir);
        assert_eq!(info.name, "my-go-service");
        Ok(())
    }

    #[test]
    fn test_detect_envault_file() -> Result<()> {
        let temp = tempdir()?;
        let project_dir = temp.path().join("my-envault-file-app");
        let nested_dir = project_dir.join("internal").join("config");
        fs::create_dir_all(&nested_dir)?;
        fs::write(project_dir.join(".envault"), "")?;

        let info = detect_project(&nested_dir)?;
        assert_eq!(info.root, project_dir);
        assert_eq!(info.name, "my-envault-file-app");
        Ok(())
    }

    #[test]
    fn test_detect_envault_dir() -> Result<()> {
        let temp = tempdir()?;
        let project_dir = temp.path().join("my-envault-dir-app");
        let nested_dir = project_dir.join("sub");
        fs::create_dir_all(&nested_dir)?;
        fs::create_dir_all(project_dir.join(".envault"))?;

        let info = detect_project(&nested_dir)?;
        assert_eq!(info.root, project_dir);
        assert_eq!(info.name, "my-envault-dir-app");
        Ok(())
    }

    #[test]
    fn test_detect_nested_marker_precedence() -> Result<()> {
        let temp = tempdir()?;
        let outer_dir = temp.path().join("monorepo");
        let inner_dir = outer_dir.join("services").join("auth");
        let deep_dir = inner_dir.join("src");
        fs::create_dir_all(&deep_dir)?;

        fs::write(outer_dir.join("package.json"), "{}")?;
        fs::write(inner_dir.join("Cargo.toml"), "")?;

        let info = detect_project(&deep_dir)?;
        assert_eq!(info.root, inner_dir);
        assert_eq!(info.name, "auth");
        assert_eq!(info.marker, Some("Cargo.toml".to_string()));
        Ok(())
    }

    #[test]
    fn test_detect_fallback_no_marker() -> Result<()> {
        let temp = tempdir()?;
        let plain_dir = temp.path().join("standalone-folder");
        fs::create_dir(&plain_dir)?;

        let info = detect_project(&plain_dir)?;
        assert_eq!(info.root, plain_dir);
        assert_eq!(info.name, "standalone-folder");
        assert_eq!(info.marker, None);
        Ok(())
    }

    #[test]
    fn test_detect_alias() -> Result<()> {
        let temp = tempdir()?;
        let project_dir = temp.path().join("alias-test");
        fs::create_dir(&project_dir)?;
        fs::write(project_dir.join("Cargo.toml"), "")?;

        let info = detect(&project_dir)?;
        assert_eq!(info.root, project_dir);
        assert_eq!(info.name, "alias-test");
        Ok(())
    }

    #[test]
    fn markers_contain_all_java_build_files() {
        for expected in [
            "Cargo.toml",
            "package.json",
            "go.mod",
            ".envault",
            "pom.xml",
            "settings.gradle.kts",
            "settings.gradle",
            "build.gradle.kts",
            "build.gradle",
        ] {
            assert!(
                MARKERS.contains(&expected),
                "MARKERS is missing '{}'",
                expected
            );
        }
    }
}
