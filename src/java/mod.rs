use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context;

/// Default minimum Java major version supported for target projects (`LAWS.bend` L9).
pub const DEFAULT_MIN_JAVA_VERSION: u32 = 17;

/// Standard OS and JVM environment variables ignored by the Spring placeholder scanner.
const IGNORED_OS_JVM_VARS: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "PWD",
    "JAVA_HOME",
    "PID",
    "TMPDIR",
    "SHELL",
    "LANG",
    "TERM",
];

/// Candidate Spring Boot configuration files relative to the project root, scanned sequentially.
const SPRING_CONFIG_CANDIDATES: &[&str] = &[
    "src/main/resources/application.properties",
    "src/main/resources/application.yml",
    "src/main/resources/application.yaml",
    "config/application.properties",
    "config/application.yml",
    "config/application.yaml",
];

/// Source from which the `java` executable was resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JavaSource {
    JavaHome,
    Path,
}

impl JavaSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            JavaSource::JavaHome => "JAVA_HOME",
            JavaSource::Path => "PATH",
        }
    }
}

/// Result of probing the local Java runtime via `java -XshowSettings:properties -version`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaProbeResult {
    pub executable: PathBuf,
    pub source: JavaSource,
    pub spec_version: Option<String>,
    pub major_version: Option<u32>,
    pub exit_success: bool,
    pub diagnostic: Option<String>,
}

/// An `UPPER_SNAKE_CASE` placeholder reference found in a Spring configuration file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceholderRef {
    pub name: String,
    pub default_value: Option<String>,
    pub file: PathBuf,
    pub line: usize,
}

/// Parses a `java.specification.version` or Java version string into its major version number.
///
/// Examples:
/// - `"1.8"`, `"1.8.0_412"` -> `Some(8)`
/// - `"17"`, `"17.0.12"` -> `Some(17)`
/// - `"21"`, `"21.0.5"` -> `Some(21)`
/// - `"25.0.3"`, `"25-ea"` -> `Some(25)`
pub fn parse_java_major_version(spec: &str) -> Option<u32> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut parts = trimmed.split('.');
    let first = parts.next()?;
    let first_digits: String = first.chars().take_while(|c| c.is_ascii_digit()).collect();
    if first_digits.is_empty() {
        return None;
    }

    let major: u32 = first_digits.parse().ok()?;
    if major == 1 {
        if let Some(second) = parts.next() {
            let second_digits: String = second.chars().take_while(|c| c.is_ascii_digit()).collect();
            if second_digits.is_empty() {
                return None;
            }
            return second_digits.parse().ok();
        }
        return Some(1);
    }

    Some(major)
}

/// Returns `true` iff `major >= min_required`.
pub fn is_java_version_supported(major: u32, min_required: u32) -> bool {
    major >= min_required
}

/// Returns `true` iff `major` satisfies the default Java 17+ target requirement (`LAWS.bend` L9).
pub fn is_java_project_supported(major: u32) -> bool {
    is_java_version_supported(major, DEFAULT_MIN_JAVA_VERSION)
}

/// Extracts `java.specification.version = <val>` from `java -XshowSettings:properties -version` output,
/// ignoring lines such as `Picked up JAVA_TOOL_OPTIONS: ...`.
pub fn extract_java_spec_version_from_output(stderr: &str) -> Option<String> {
    for line in stderr.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("java.specification.version") {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                let val = val.trim();
                if !val.is_empty() {
                    let token = val.split_whitespace().next().unwrap_or(val);
                    return Some(token.to_string());
                }
            }
        }
    }
    None
}

/// Resolves the `java` executable from an optional `JAVA_HOME` value, falling back to `"java"` on `PATH`.
pub fn find_java_executable_from_home(java_home: Option<&OsStr>) -> (PathBuf, JavaSource) {
    let exe_name = if cfg!(windows) { "java.exe" } else { "java" };
    if let Some(home) = java_home.filter(|h| !h.is_empty()) {
        let candidate = PathBuf::from(home).join("bin").join(exe_name);
        if candidate.is_file() {
            return (candidate, JavaSource::JavaHome);
        }
    }
    (PathBuf::from("java"), JavaSource::Path)
}

/// Finds the preferred `java` executable: `$JAVA_HOME/bin/java` if it exists, otherwise `"java"` on `PATH`.
pub fn find_java_executable() -> PathBuf {
    let java_home = std::env::var_os("JAVA_HOME");
    find_java_executable_from_home(java_home.as_deref()).0
}

/// Probes the local Java installation by executing `java -XshowSettings:properties -version`.
///
/// Handles missing binaries and non-zero exits (such as the macOS `/usr/bin/java` stub when no JDK
/// is installed) cleanly without failing the command.
pub fn probe_java_runtime() -> JavaProbeResult {
    let java_home = std::env::var_os("JAVA_HOME");
    let (executable, source) = find_java_executable_from_home(java_home.as_deref());

    let output = match Command::new(&executable)
        .args(["-XshowSettings:properties", "-version"])
        .output()
    {
        Ok(out) => out,
        Err(err) => {
            return JavaProbeResult {
                executable,
                source,
                spec_version: None,
                major_version: None,
                exit_success: false,
                diagnostic: Some(err.to_string()),
            };
        }
    };

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);

    if !output.status.success() {
        let msg = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            format!("exited with status {}", output.status)
        };
        return JavaProbeResult {
            executable,
            source,
            spec_version: None,
            major_version: None,
            exit_success: false,
            diagnostic: Some(msg),
        };
    }

    let spec_version = extract_java_spec_version_from_output(&stderr)
        .or_else(|| extract_java_spec_version_from_output(&stdout));
    let major_version = spec_version.as_deref().and_then(parse_java_major_version);
    let diagnostic = if spec_version.is_none() {
        Some("java.specification.version was not found in java output".to_string())
    } else if major_version.is_none() {
        spec_version
            .as_ref()
            .map(|v| format!("could not parse major version from '{v}'"))
    } else {
        None
    };

    JavaProbeResult {
        executable,
        source,
        spec_version,
        major_version,
        exit_success: true,
        diagnostic,
    }
}

fn is_upper_snake_case(token: &str) -> bool {
    let mut bytes = token.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !first.is_ascii_uppercase() {
        return false;
    }
    bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

fn is_ignored_os_jvm_var(name: &str) -> bool {
    IGNORED_OS_JVM_VARS.contains(&name)
}

fn scan_line_placeholders(
    line_text: &str,
    rel_file: &Path,
    line_number: usize,
    out: &mut Vec<PlaceholderRef>,
) {
    let bytes = line_text.as_bytes();
    let mut i = 0;
    while i + 2 <= bytes.len() {
        if bytes[i] == b'$' && bytes[i + 1] == b'{' {
            let content_start = i + 2;
            let mut j = content_start;
            let mut depth = 1usize;
            while j < bytes.len() {
                if bytes[j] == b'{' {
                    depth += 1;
                } else if bytes[j] == b'}' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                j += 1;
            }

            if depth == 0 {
                let inner = &line_text[content_start..j];
                let (name, default_value) = match inner.split_once(':') {
                    Some((n, def)) => (n, Some(def.to_string())),
                    None => (inner, None),
                };

                if is_upper_snake_case(name) && !is_ignored_os_jvm_var(name) {
                    out.push(PlaceholderRef {
                        name: name.to_string(),
                        default_value,
                        file: rel_file.to_path_buf(),
                        line: line_number,
                    });
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
}

/// Sequentially scans Spring configuration files under `project_root` for `${UPPER_SNAKE_CASE(:default)?}` placeholders.
///
/// Checks `src/main/resources/application.{properties,yml,yaml}` and
/// `config/application.{properties,yml,yaml}` if present. Ignores lowercase/dotted Spring tokens
/// (such as `${server.port}` and `${random.uuid}`) and standard OS/JVM variables.
pub fn scan_spring_placeholders(project_root: &Path) -> anyhow::Result<Vec<PlaceholderRef>> {
    let mut results = Vec::new();

    for rel in SPRING_CONFIG_CANDIDATES {
        let full_path = project_root.join(rel);
        if !full_path.is_file() {
            continue;
        }

        let contents = std::fs::read_to_string(&full_path)
            .with_context(|| format!("failed to read {}", full_path.display()))?;
        let is_properties = rel.ends_with(".properties");
        let rel_path = PathBuf::from(rel);

        for (idx, line) in contents.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') || (is_properties && trimmed.starts_with('!')) {
                continue;
            }
            scan_line_placeholders(line, &rel_path, idx + 1, &mut results);
        }
    }

    Ok(results)
}

/// Evaluates whether `envault java check` should succeed (`true`) or fail (`false`).
///
/// When `min_version` is `None`, the check is purely advisory and always returns `true`.
/// When `min_version` is `Some(min)`, returns `true` only if a JDK major version `>= min` was found.
pub fn evaluate_java_check(major_version: Option<u32>, min_version: Option<u32>) -> bool {
    match min_version {
        None => true,
        Some(min) => major_version.is_some_and(|major| is_java_version_supported(major, min)),
    }
}

/// Formats the human-readable diagnostic report for `envault java check`.
pub fn format_java_check_report(
    probe: &JavaProbeResult,
    min_version: Option<u32>,
    placeholders: &[PlaceholderRef],
) -> String {
    let mut out = String::new();
    out.push_str("Java environment check\n");
    out.push_str(&format!(
        "  Executable: {} (source: {})\n",
        probe.executable.display(),
        probe.source.as_str()
    ));

    match (&probe.spec_version, probe.major_version) {
        (Some(spec), Some(major)) => {
            out.push_str(&format!("  Version:    Java {major} (spec: {spec})\n"));
        }
        (Some(spec), None) => {
            out.push_str(&format!("  Version:    unknown (spec: {spec})\n"));
        }
        (None, _) => {
            out.push_str("  Version:    not detected\n");
        }
    }

    if let Some(diag) = &probe.diagnostic {
        out.push_str(&format!("  Detail:     {diag}\n"));
    }

    let target_min = min_version.unwrap_or(DEFAULT_MIN_JAVA_VERSION);
    let mode_label = if min_version.is_some() {
        format!("required >= {target_min}")
    } else {
        format!("advisory {target_min}+")
    };
    match probe.major_version {
        Some(major) if is_java_version_supported(major, target_min) => {
            out.push_str(&format!("  Status:     OK ({mode_label})\n"));
        }
        Some(major) => {
            out.push_str(&format!(
                "  Status:     WARN Java {major} is below {target_min} ({mode_label})\n"
            ));
        }
        None => {
            out.push_str(&format!(
                "  Status:     WARN no working JDK detected ({mode_label})\n"
            ));
        }
    }

    if placeholders.is_empty() {
        out.push_str("  Placeholders: none found in Spring application config files.\n");
    } else {
        out.push_str(&format!(
            "  Placeholders ({} found in Spring config):\n",
            placeholders.len()
        ));
        for ph in placeholders {
            match &ph.default_value {
                Some(def) => out.push_str(&format!(
                    "    - {} (default: {}) [{}:{}]\n",
                    ph.name,
                    def,
                    ph.file.display(),
                    ph.line
                )),
                None => out.push_str(&format!(
                    "    - {} (no default) [{}:{}]\n",
                    ph.name,
                    ph.file.display(),
                    ph.line
                )),
            }
        }
    }

    out.push_str(
        "  Note: VS Code F5 launch configs, Maven Toolchains, and Gradle Toolchains may select a\n",
    );
    out.push_str(
        "        different JDK than JAVA_HOME/PATH (JDT.LS itself requires JDK 21+ to run).\n",
    );
    out
}

/// Runs the advisory `envault java check` diagnostic on `project_root`.
///
/// Returns `Ok(false)` only when `min_version` (`--min`) was explicitly requested and either no JDK
/// was found or the detected major version is less than `min`. When `min_version` is `None`, this
/// command stays purely advisory and always returns `Ok(true)`.
pub fn handle_java_check(project_root: &Path, min_version: Option<u32>) -> anyhow::Result<bool> {
    let probe = probe_java_runtime();
    let placeholders = scan_spring_placeholders(project_root)?;
    let report = format_java_check_report(&probe, min_version, &placeholders);
    print!("{report}");
    Ok(evaluate_java_check(probe.major_version, min_version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    // --- 1:1 Bend-law tests (LAWS.bend L9) ---

    #[test]
    fn java17_project_accepted() {
        assert!(is_java_project_supported(17));
        assert!(is_java_version_supported(17, 17));
    }

    #[test]
    fn java_below_17_rejected() {
        for v in 0..17 {
            assert!(
                !is_java_project_supported(v),
                "Java {v} must be below the Java 17+ threshold"
            );
        }
    }

    #[test]
    fn java17_plus_project_accepted() {
        for k in 0..=30 {
            assert!(
                is_java_project_supported(17 + k),
                "Java {} must be accepted",
                17 + k
            );
        }
    }

    #[test]
    fn java_project_monotone() {
        for v in 0..=40 {
            if is_java_project_supported(v) {
                assert!(
                    is_java_project_supported(v + 1),
                    "support must be monotone from {v} to {}",
                    v + 1
                );
            }
        }
    }

    // --- Version parsing & stderr extraction tests ---

    #[test]
    fn test_parse_java_major_version_variants() {
        assert_eq!(parse_java_major_version("1.8"), Some(8));
        assert_eq!(parse_java_major_version("1.8.0_412"), Some(8));
        assert_eq!(parse_java_major_version("17"), Some(17));
        assert_eq!(parse_java_major_version("17.0.12"), Some(17));
        assert_eq!(parse_java_major_version("21"), Some(21));
        assert_eq!(parse_java_major_version("21.0.5"), Some(21));
        assert_eq!(parse_java_major_version("25.0.3"), Some(25));
        assert_eq!(parse_java_major_version("25-ea"), Some(25));
        assert_eq!(parse_java_major_version("  21.0.5+11-LTS  "), Some(21));

        assert_eq!(parse_java_major_version(""), None);
        assert_eq!(parse_java_major_version("   "), None);
        assert_eq!(parse_java_major_version("invalid"), None);
        assert_eq!(parse_java_major_version("1."), None);
    }

    #[test]
    fn test_extract_java_spec_version_ignores_java_tool_options_noise() {
        let stderr = "\
Picked up JAVA_TOOL_OPTIONS: -Dfile.encoding=UTF-8 -Djava.specification.version=99
Property settings:
    file.encoding = UTF-8
    java.home = /Library/Java/JavaVirtualMachines/temurin-21.jdk/Contents/Home
    java.specification.version = 21
    java.vendor = Eclipse Adoptium
openjdk version \"21.0.5\" 2024-10-15 LTS
";
        assert_eq!(
            extract_java_spec_version_from_output(stderr),
            Some("21".to_string())
        );

        let stderr_java8 = "\
Picked up JAVA_TOOL_OPTIONS: -Xmx512m
Property settings:
    java.specification.version = 1.8
";
        assert_eq!(
            extract_java_spec_version_from_output(stderr_java8),
            Some("1.8".to_string())
        );

        let macos_stub_stderr = "The operation couldn’t be completed. Unable to locate a Java Runtime.\nPlease visit http://www.java.com for information on installing Java.\n";
        assert_eq!(
            extract_java_spec_version_from_output(macos_stub_stderr),
            None
        );
    }

    #[test]
    fn test_find_java_executable_from_home_prefers_existing_java_home() {
        let temp = tempdir().unwrap();
        let bin_dir = temp.path().join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let exe_name = if cfg!(windows) { "java.exe" } else { "java" };
        let fake_java = bin_dir.join(exe_name);
        std::fs::write(&fake_java, "").unwrap();

        let (resolved, source) = find_java_executable_from_home(Some(temp.path().as_os_str()));
        assert_eq!(resolved, fake_java);
        assert_eq!(source, JavaSource::JavaHome);

        let missing_home = temp.path().join("does-not-exist");
        let (fallback, fallback_source) =
            find_java_executable_from_home(Some(missing_home.as_os_str()));
        assert_eq!(fallback, PathBuf::from("java"));
        assert_eq!(fallback_source, JavaSource::Path);

        let (none_home, none_source) = find_java_executable_from_home(None);
        assert_eq!(none_home, PathBuf::from("java"));
        assert_eq!(none_source, JavaSource::Path);
    }

    // --- Spring placeholder scanner tests ---

    #[test]
    fn test_scan_spring_placeholders_jdbc_default_split_once() {
        let temp = tempdir().unwrap();
        let res_dir = temp.path().join("src/main/resources");
        std::fs::create_dir_all(&res_dir).unwrap();
        std::fs::write(
            res_dir.join("application.properties"),
            "\
# Example comment ${IGNORED_COMMENT}
spring.datasource.url=${DB_URL:jdbc:postgresql://localhost:5432/app}
spring.datasource.password=${DB_PASSWORD}
server.port=${server.port:8080}
app.instance=${random.uuid}
app.home=${HOME}/data
app.java=${JAVA_HOME}
",
        )
        .unwrap();

        let refs = scan_spring_placeholders(temp.path()).unwrap();
        assert_eq!(refs.len(), 2);

        assert_eq!(refs[0].name, "DB_URL");
        assert_eq!(
            refs[0].default_value.as_deref(),
            Some("jdbc:postgresql://localhost:5432/app")
        );
        assert_eq!(
            refs[0].file,
            PathBuf::from("src/main/resources/application.properties")
        );
        assert_eq!(refs[0].line, 2);

        assert_eq!(refs[1].name, "DB_PASSWORD");
        assert_eq!(refs[1].default_value, None);
        assert_eq!(refs[1].line, 3);
    }

    #[test]
    fn test_scan_spring_placeholders_yml_and_config_dirs() {
        let temp = tempdir().unwrap();
        let config_dir = temp.path().join("config");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::write(
            config_dir.join("application.yml"),
            "\
spring:
  application:
    name: ${spring.application.name:demo}
  kafka:
    bootstrap-servers: ${KAFKA_BROKERS:localhost:9092}
  security:
    jwt-secret: ${JWT_SECRET}
",
        )
        .unwrap();

        let refs = scan_spring_placeholders(temp.path()).unwrap();
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].name, "KAFKA_BROKERS");
        assert_eq!(refs[0].default_value.as_deref(), Some("localhost:9092"));
        assert_eq!(refs[0].file, PathBuf::from("config/application.yml"));
        assert_eq!(refs[1].name, "JWT_SECRET");
        assert_eq!(refs[1].default_value, None);
    }

    #[test]
    fn test_evaluate_java_check_advisory_vs_strict() {
        // Advisory mode (None) always passes regardless of missing/old JDK
        assert!(evaluate_java_check(None, None));
        assert!(evaluate_java_check(Some(8), None));
        assert!(evaluate_java_check(Some(17), None));
        assert!(evaluate_java_check(Some(21), None));

        // Strict mode (--min) fails if missing or below min
        assert!(!evaluate_java_check(None, Some(17)));
        assert!(!evaluate_java_check(Some(8), Some(17)));
        assert!(evaluate_java_check(Some(17), Some(17)));
        assert!(evaluate_java_check(Some(21), Some(17)));
        assert!(!evaluate_java_check(Some(17), Some(21)));
        assert!(evaluate_java_check(Some(21), Some(21)));
    }
}
