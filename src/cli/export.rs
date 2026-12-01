use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::Context;

/// Supported output formats for `envault export`.
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Env,
}

/// Options controlling `envault export` execution and safety guards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportOptions<'a> {
    pub format: ExportFormat,
    pub output: Option<&'a Path>,
    pub schema: Option<&'a Path>,
    pub validate: bool,
    pub force: bool,
}

/// Target platform model for export safety classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Unix,
    Windows,
}

/// Git status of a candidate export output path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitStatus {
    Ignored,
    Untracked,
    Tracked,
    Unknown,
    NotARepo,
}

/// Classified export target kind mirroring `LAWS.bend` / `envault_java.bend`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    StdoutTtyOrPipe,
    StdoutRegularFile,
    FileTarget {
        is_symlink: bool,
        is_blocked_dir: bool,
        git: GitStatus,
        perm_ok: bool,
    },
}

/// Pure policy check matching `LAWS.bend` (`L6`/`L7`/`L8`):
/// - Invalid schema (`!schema_valid`) is never overridable (`force_never_overrides_invalid_schema`).
/// - Stdout redirected to a regular file is always refused (`stdout_regular_file_refused`).
/// - Symlinks, blocked directories, tracked files, and missing permission guarantees are never overridable.
/// - Untracked/unknown/non-repo targets require `force = true`; ignored targets do not.
pub fn can_export_target(
    _platform: Platform,
    target: TargetKind,
    schema_valid: bool,
    force: bool,
) -> bool {
    if !schema_valid {
        return false;
    }

    match target {
        TargetKind::StdoutTtyOrPipe => true,
        TargetKind::StdoutRegularFile => false,
        TargetKind::FileTarget {
            is_symlink,
            is_blocked_dir,
            git,
            perm_ok,
        } => {
            if is_symlink || is_blocked_dir || !perm_ok {
                return false;
            }
            match git {
                GitStatus::Ignored => true,
                GitStatus::Tracked => false,
                GitStatus::Untracked | GitStatus::Unknown | GitStatus::NotARepo => force,
            }
        }
    }
}

/// Returns `true` iff `key` matches `^[A-Za-z_][A-Za-z0-9_]*$`.
pub fn is_valid_env_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn needs_env_quotes(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    value.chars().any(|c| {
        c.is_whitespace() || matches!(c, '#' | '$' | '=' | '\'' | '"' | '\\') || c.is_control()
    })
}

/// Serializes a single `(key, value)` entry in `vscode-java-debug` `.env` grammar.
///
/// Rejects invalid keys (`^[A-Za-z_][A-Za-z0-9_]*$`) and values containing `\0`, `\r`, or `\n`.
/// Double-quotes and escapes (`\\`, `\"`) values containing spaces, `#`, `$`, `=`, quotes,
/// backslashes, or empty strings so `parse_env_line` round-trips cleanly.
pub fn serialize_env_entry(key: &str, value: &str) -> anyhow::Result<String> {
    if !is_valid_env_key(key) {
        anyhow::bail!(
            "refusing to export invalid environment variable key '{}': must match ^[A-Za-z_][A-Za-z0-9_]*$",
            key
        );
    }
    if value.contains('\0') || value.contains('\r') || value.contains('\n') {
        anyhow::bail!(
            "refusing to export value for key '{}': control characters (\\0, \\r, \\n) are not allowed in .env files",
            key
        );
    }

    if !needs_env_quotes(value) {
        return Ok(format!("{key}={value}"));
    }

    let mut escaped = String::with_capacity(value.len() + 2);
    escaped.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            other => escaped.push(other),
        }
    }
    escaped.push('"');
    Ok(format!("{key}={escaped}"))
}

/// Parses a single `.env` entry line matching the `vscode-java-debug` `.env` consumer grammar.
pub fn parse_env_line(line: &str) -> anyhow::Result<(String, String)> {
    if line.contains('\0') || line.contains('\r') || line.contains('\n') {
        anyhow::bail!("invalid .env line: must not contain \\0, \\r, or \\n");
    }

    let (raw_key, raw_val) = line
        .split_once('=')
        .ok_or_else(|| anyhow::anyhow!("invalid .env line: missing '='"))?;

    if !is_valid_env_key(raw_key) {
        anyhow::bail!("invalid .env key '{}'", raw_key);
    }

    let trimmed = raw_val.trim();
    if let Some(after_open) = trimmed.strip_prefix('"') {
        let mut out = String::with_capacity(after_open.len());
        let mut chars = after_open.chars();
        let mut closed = false;
        while let Some(ch) = chars.next() {
            match ch {
                '"' => {
                    if chars.next().is_some() {
                        anyhow::bail!("unexpected trailing characters after closing quote");
                    }
                    closed = true;
                    break;
                }
                '\\' => {
                    let next = chars.next().ok_or_else(|| {
                        anyhow::anyhow!("unterminated escape sequence in .env value")
                    })?;
                    match next {
                        '\\' => out.push('\\'),
                        '"' => out.push('"'),
                        other => anyhow::bail!("unsupported escape '\\{}' in .env value", other),
                    }
                }
                other => out.push(other),
            }
        }
        if !closed {
            anyhow::bail!("unterminated double-quoted .env value");
        }
        return Ok((raw_key.to_string(), out));
    }

    if let Some(after_open) = trimmed.strip_prefix('\'') {
        let inner = after_open
            .strip_suffix('\'')
            .ok_or_else(|| anyhow::anyhow!("unterminated single-quoted .env value"))?;
        if inner.contains('\'') {
            anyhow::bail!("unescaped single quote inside single-quoted .env value");
        }
        return Ok((raw_key.to_string(), inner.to_string()));
    }

    if trimmed.contains('"') || trimmed.contains('\'') {
        anyhow::bail!("ambiguous unescaped quote in unquoted .env value");
    }

    // Standard dotenv strips inline `# comment` on unquoted values when `#` starts at
    // beginning or follows whitespace.
    let mut unquoted = trimmed;
    if unquoted.starts_with('#') {
        unquoted = "";
    } else if let Some(idx) = unquoted
        .char_indices()
        .find(|&(i, c)| {
            c == '#'
                && unquoted[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace)
        })
        .map(|(i, _)| i)
    {
        unquoted = unquoted[..idx].trim_end();
    }

    Ok((raw_key.to_string(), unquoted.to_string()))
}

/// Formats a sorted environment map as `.env` lines (`KEY=VAL\n`).
pub fn format_env_map(env_map: &BTreeMap<String, String>) -> anyhow::Result<String> {
    let mut out = String::new();
    for (key, value) in env_map {
        let line = serialize_env_entry(key, value)?;
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

/// Lexically normalizes `.` and `..` components of a path into clean string segments.
pub fn normalize_path_segments(path: &Path) -> Vec<String> {
    let mut stack: Vec<String> = Vec::new();
    let has_root = path.components().any(|c| matches!(c, Component::RootDir));

    for comp in path.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
            Component::ParentDir => {
                if let Some(last) = stack.last() {
                    if last != ".." {
                        stack.pop();
                    } else if !has_root {
                        stack.push("..".to_string());
                    }
                } else if !has_root {
                    stack.push("..".to_string());
                }
            }
            Component::Normal(os) => {
                stack.push(os.to_string_lossy().into_owned());
            }
        }
    }
    stack
}

fn normalize_path_buf(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    let mut normal_depth = 0usize;
    let mut has_root = false;

    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => {
                out.push(std::path::MAIN_SEPARATOR_STR);
                has_root = true;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if normal_depth > 0 {
                    out.pop();
                    normal_depth -= 1;
                } else if !has_root {
                    out.push("..");
                }
            }
            Component::Normal(s) => {
                out.push(s);
                normal_depth += 1;
            }
        }
    }

    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

fn eq_segment(a: &str, b: &str) -> bool {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        a.eq_ignore_ascii_case(b)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        a == b
    }
}

fn is_build_output_dir(seg: &str) -> bool {
    eq_segment(seg, "target")
        || eq_segment(seg, "build")
        || eq_segment(seg, "out")
        || eq_segment(seg, "bin")
        || eq_segment(seg, ".git")
}

/// Checks normalized path segments against blocked Java resource (`**/src/*/resources/**`)
/// and build output (`target`, `build`, `out`, `bin`, `.git`) directory rules.
pub fn is_blocked_segments(segments: &[String]) -> bool {
    let dir_len = segments.len().saturating_sub(1);
    if segments[..dir_len].iter().any(|s| is_build_output_dir(s)) {
        return true;
    }

    if segments
        .windows(3)
        .any(|w| eq_segment(&w[0], "src") && eq_segment(&w[2], "resources"))
    {
        return true;
    }

    false
}

/// Returns `true` if `path` (after lexical normalization) targets a blocked resource or build directory.
pub fn is_blocked_path(path: &Path) -> bool {
    let segments = normalize_path_segments(path);
    is_blocked_segments(&segments)
}

fn find_git_anchor(abs_norm: &Path) -> Option<PathBuf> {
    let start = abs_norm.parent().unwrap_or(abs_norm);
    for anc in start.ancestors() {
        if anc.as_os_str().is_empty() {
            continue;
        }
        if anc.join(".git").exists() {
            return Some(anc.to_path_buf());
        }
    }
    None
}

fn reject_if_symlink(path: &Path) -> anyhow::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                anyhow::bail!(
                    "refusing export: path '{}' is a symbolic link (even with --force)",
                    path.display()
                );
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => {
            Err(err).with_context(|| format!("failed to inspect metadata for '{}'", path.display()))
        }
    }
}

fn check_ancestors_under_base(base: &Path, abs_norm: &Path) -> anyhow::Result<()> {
    let Ok(rel) = abs_norm.strip_prefix(base) else {
        return Ok(());
    };
    let mut cur = base.to_path_buf();
    for comp in rel.components() {
        if let Component::Normal(part) = comp {
            cur.push(part);
            reject_if_symlink(&cur)?;
        }
    }
    Ok(())
}

fn check_symlink_guard(out_path: &Path, abs_norm: &Path, cwd_norm: &Path) -> anyhow::Result<()> {
    reject_if_symlink(out_path)?;
    if let Ok(meta) = std::fs::symlink_metadata(out_path)
        && meta.is_dir()
    {
        anyhow::bail!(
            "refusing export: output path '{}' is a directory",
            out_path.display()
        );
    }

    if out_path.is_relative() {
        let mut cur = PathBuf::new();
        for comp in out_path.components() {
            match comp {
                Component::CurDir => cur.push("."),
                Component::ParentDir => cur.push(".."),
                Component::Normal(part) => {
                    cur.push(part);
                    reject_if_symlink(&cur)?;
                }
                Component::Prefix(_) | Component::RootDir => {}
            }
        }
    }

    if let Some(git_anchor) = find_git_anchor(abs_norm) {
        check_ancestors_under_base(&git_anchor, abs_norm)?;
    }

    check_ancestors_under_base(cwd_norm, abs_norm)?;
    Ok(())
}

fn check_blocked_dirs_guard(
    out_path: &Path,
    abs_norm: &Path,
    cwd_norm: &Path,
) -> anyhow::Result<()> {
    if is_blocked_path(out_path) {
        anyhow::bail!(
            "refusing export to blocked resource/build path '{}' (even with --force)",
            out_path.display()
        );
    }

    if let Some(git_anchor) = find_git_anchor(abs_norm)
        && let Ok(rel) = abs_norm.strip_prefix(&git_anchor)
        && is_blocked_path(rel)
    {
        anyhow::bail!(
            "refusing export to blocked resource/build path '{}' inside repository (even with --force)",
            out_path.display()
        );
    }

    if let Ok(rel) = abs_norm.strip_prefix(cwd_norm)
        && is_blocked_path(rel)
    {
        anyhow::bail!(
            "refusing export to blocked resource/build path '{}' (even with --force)",
            out_path.display()
        );
    }

    if let Ok(project_info) = crate::project::detect_project(cwd_norm) {
        let proj_root = normalize_path_buf(&project_info.root);
        if let Ok(rel) = abs_norm.strip_prefix(&proj_root)
            && is_blocked_path(rel)
        {
            anyhow::bail!(
                "refusing export to blocked resource/build path '{}' inside project (even with --force)",
                out_path.display()
            );
        }
    }

    Ok(())
}

/// Inspects the Git tracking / ignore state of `abs_norm` using `git ls-files` and `git check-ignore`.
pub fn inspect_git_status(abs_norm: &Path) -> anyhow::Result<GitStatus> {
    let mut existing = abs_norm.parent().unwrap_or(abs_norm).to_path_buf();
    let mut tail_parts: Vec<std::ffi::OsString> = Vec::new();
    if let Some(name) = abs_norm.file_name() {
        tail_parts.push(name.to_os_string());
    }

    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        tail_parts.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            break;
        };
        if parent.as_os_str().is_empty() {
            existing = PathBuf::from(".");
            break;
        }
        existing = parent.to_path_buf();
    }

    let canonical_anchor = existing
        .canonicalize()
        .with_context(|| format!("failed to canonicalize directory {}", existing.display()))?;
    let mut canonical_target = canonical_anchor.clone();
    for part in tail_parts.iter().rev() {
        canonical_target.push(part);
    }

    let has_dot_git = canonical_anchor
        .ancestors()
        .any(|a| a.join(".git").exists());

    let inside_out = Command::new("git")
        .arg("-C")
        .arg(&canonical_anchor)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output();

    let Ok(inside) = inside_out else {
        return Ok(if has_dot_git {
            GitStatus::Unknown
        } else {
            GitStatus::NotARepo
        });
    };

    if !inside.status.success() {
        return Ok(if has_dot_git {
            GitStatus::Unknown
        } else {
            GitStatus::NotARepo
        });
    }

    let is_inside = String::from_utf8_lossy(&inside.stdout).trim() == "true";
    if !is_inside {
        return Ok(GitStatus::Unknown);
    }

    let toplevel_out = Command::new("git")
        .arg("-C")
        .arg(&canonical_anchor)
        .args(["rev-parse", "--show-toplevel"])
        .output();
    let Ok(toplevel) = toplevel_out else {
        return Ok(GitStatus::Unknown);
    };
    if !toplevel.status.success() {
        return Ok(GitStatus::Unknown);
    }

    let raw_root = PathBuf::from(String::from_utf8_lossy(&toplevel.stdout).trim());
    let repo_root = raw_root.canonicalize().unwrap_or(raw_root);
    let Ok(rel_target) = canonical_target.strip_prefix(&repo_root) else {
        return Ok(GitStatus::NotARepo);
    };

    let tracked = Command::new("git")
        .arg("-C")
        .arg(&repo_root)
        .args(["ls-files", "--error-unmatch", "--"])
        .arg(rel_target)
        .output();

    match tracked {
        Ok(out) if out.status.success() => return Ok(GitStatus::Tracked),
        Ok(out) if out.status.code() == Some(1) => {}
        _ => return Ok(GitStatus::Unknown),
    }

    let ignored = Command::new("git")
        .arg("-C")
        .arg(&repo_root)
        .args(["check-ignore", "-q", "--"])
        .arg(rel_target)
        .output();

    match ignored {
        Ok(out) if out.status.success() => Ok(GitStatus::Ignored),
        Ok(out) if out.status.code() == Some(1) => Ok(GitStatus::Untracked),
        _ => Ok(GitStatus::Unknown),
    }
}

#[cfg(unix)]
/// Verifies that the given file descriptor does not refer to a regular file.
pub fn check_fd_not_regular_file(fd: std::os::fd::BorrowedFd<'_>) -> anyhow::Result<()> {
    let owned_fd = fd
        .try_clone_to_owned()
        .context("failed to inspect stdout file descriptor")?;
    let file = std::fs::File::from(owned_fd);
    let metadata = file.metadata().context("failed to read stdout metadata")?;
    if metadata.file_type().is_file() {
        anyhow::bail!(
            "refusing to write secrets to stdout redirected to a regular file; use --output <PATH> instead"
        );
    }
    Ok(())
}

#[cfg(unix)]
fn ensure_stdout_not_regular_file() -> anyhow::Result<()> {
    use std::os::fd::AsFd;
    check_fd_not_regular_file(std::io::stdout().as_fd())
}

fn write_atomic_secret_file(out_path: &Path, content: &str) -> anyhow::Result<()> {
    let parent = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    std::fs::create_dir_all(parent).with_context(|| {
        format!(
            "failed to create parent directory for '{}'",
            out_path.display()
        )
    })?;

    let mut tmp = tempfile::NamedTempFile::new_in(parent).with_context(|| {
        format!(
            "failed to create temporary export file in '{}'",
            parent.display()
        )
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o600);
        tmp.as_file()
            .set_permissions(perms)
            .context("failed to set 0600 permissions on temporary export file")?;
        let actual_mode = tmp
            .as_file()
            .metadata()
            .context("failed to verify permissions on temporary export file")?
            .permissions()
            .mode()
            & 0o777;
        if actual_mode != 0o600 {
            anyhow::bail!(
                "refusing export: expected 0600 permissions on temp file, got {:04o}",
                actual_mode
            );
        }
    }

    #[cfg(windows)]
    {
        eprintln!(
            "warning: Windows does not enforce POSIX 0600 permissions on '{}'; ensure directory ACLs restrict access to your user account",
            out_path.display()
        );
    }

    tmp.write_all(content.as_bytes())
        .context("failed to write exported environment entries")?;
    tmp.as_file()
        .sync_all()
        .context("failed to sync exported environment file to disk")?;
    tmp.persist(out_path)
        .map_err(|e| e.error)
        .with_context(|| format!("failed to persist export file to '{}'", out_path.display()))?;

    Ok(())
}

/// Handles `envault export` with schema validation, key/value escaping, path/symlink/git
/// safety guards, stdout regular-file refusal, and atomic `0600` file writes.
pub fn handle_export<'a>(
    db_path: &Path,
    project: &str,
    scope: &str,
    password: impl Into<Option<&'a str>>,
    opts: ExportOptions<'_>,
) -> anyhow::Result<()> {
    let strict_schema = opts.validate || opts.schema.is_some();
    let bundle = crate::cli::run::load_env_bundle(
        db_path,
        project,
        scope,
        password,
        opts.schema,
        strict_schema,
    )?;

    if opts.validate {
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
                eprintln!("No .env.schema found. Validation skipped.");
            }
        }
    }

    let rendered = match opts.format {
        ExportFormat::Env => format_env_map(&bundle.env_map)?,
    };

    let Some(out_path) = opts.output else {
        #[cfg(unix)]
        ensure_stdout_not_regular_file()?;

        print!("{rendered}");
        std::io::stdout()
            .flush()
            .context("failed to flush stdout")?;
        return Ok(());
    };

    if out_path.as_os_str().is_empty() || out_path.file_name().is_none() {
        anyhow::bail!(
            "invalid output path '{}': expected a file path",
            out_path.display()
        );
    }

    let cwd = std::env::current_dir().context("failed to determine current working directory")?;
    let cwd_norm = normalize_path_buf(&cwd);
    let abs_raw = if out_path.is_absolute() {
        out_path.to_path_buf()
    } else {
        cwd.join(out_path)
    };
    let abs_norm = normalize_path_buf(&abs_raw);

    check_symlink_guard(out_path, &abs_norm, &cwd_norm)?;
    check_blocked_dirs_guard(out_path, &abs_norm, &cwd_norm)?;

    let git_status = inspect_git_status(&abs_norm)?;
    match git_status {
        GitStatus::Tracked => {
            anyhow::bail!(
                "refusing export: '{}' is tracked by Git (even with --force)",
                out_path.display()
            );
        }
        GitStatus::Ignored => {}
        GitStatus::Untracked => {
            if !opts.force {
                anyhow::bail!(
                    "refusing export: '{}' is untracked and not gitignored; add it to .gitignore or pass --force",
                    out_path.display()
                );
            }
        }
        GitStatus::Unknown => {
            if !opts.force {
                anyhow::bail!(
                    "refusing export: unable to verify Git ignore status for '{}' (fail-closed); pass --force to override",
                    out_path.display()
                );
            }
        }
        GitStatus::NotARepo => {
            if !opts.force {
                anyhow::bail!(
                    "refusing export: '{}' is outside a Git repository; pass --force to write outside a repo",
                    out_path.display()
                );
            }
        }
    }

    write_atomic_secret_file(out_path, &rendered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::VaultClient;
    use tempfile::tempdir;

    // --- L2: Path normalization and resource/build output guards ---

    #[test]
    fn guard_normalize_invariant() {
        let paths = [
            "config/../src/main/resources/app.properties",
            "./a/./b/../target/.env.local",
            "src/./test/resources/secrets.env",
            "foo/bar/../../.env.local",
            "build/classes/.env",
            "out/production/.env",
            "bin/debug/.env",
            "config/.env.local",
        ];
        for raw in paths {
            let p = Path::new(raw);
            let norm_segs = normalize_path_segments(p);
            assert_eq!(
                is_blocked_path(p),
                is_blocked_segments(&norm_segs),
                "normalization invariant failed for {raw}"
            );
        }
    }

    #[test]
    fn resources_dotdot_blocked() {
        assert!(is_blocked_path(Path::new(
            "config/../src/main/resources/app.properties"
        )));
        assert!(is_blocked_path(Path::new(
            "config/../src/test/resources/app.properties"
        )));
        assert!(is_blocked_path(Path::new(
            "config/../src/custom/resources/app.properties"
        )));
        assert!(is_blocked_path(Path::new(
            "module-a/src/integrationTest/resources/.env.local"
        )));
    }

    #[test]
    fn build_outputs_blocked() {
        assert!(is_blocked_path(Path::new("target/.env.local")));
        assert!(is_blocked_path(Path::new("build/.env.local")));
        assert!(is_blocked_path(Path::new("out/.env.local")));
        assert!(is_blocked_path(Path::new("bin/.env.local")));
        assert!(is_blocked_path(Path::new("sub/target/classes/.env")));
        assert!(!is_blocked_path(Path::new(".env.local")));
        assert!(!is_blocked_path(Path::new("config/.env.local")));
    }

    // --- L3: Key charset & .env escaping round-trip ---

    #[test]
    fn digit_start_key_rejected() {
        for key in ["0", "1ABC", "9_FOO"] {
            assert!(!is_valid_env_key(key));
            assert!(serialize_env_entry(key, "val").is_err());
        }
        assert!(!is_valid_env_key(""));
    }

    #[test]
    fn bad_char_key_rejected() {
        for key in [
            "FOO-BAR", "FOO.BAR", "FOO BAR", "FOO=BAR", "FOO\nBAR", "FOO$BAR", "ÜBER",
        ] {
            assert!(!is_valid_env_key(key), "key '{key}' should be rejected");
            assert!(serialize_env_entry(key, "val").is_err());
        }
        assert!(is_valid_env_key("_VALID_123"));
        assert!(is_valid_env_key("SPRING_DATASOURCE_URL"));
    }

    #[test]
    fn newline_val_rejected() {
        for bad in ["line1\nline2", "line1\rline2", "line1\r\nline2", "a\0b"] {
            assert!(
                serialize_env_entry("KEY", bad).is_err(),
                "value {:?} should be rejected",
                bad
            );
        }
    }

    #[test]
    fn env_val_roundtrip() {
        let values = [
            "simple_value",
            "",
            "hello world",
            "  leading_and_trailing  ",
            "tab\tseparated",
            "contains # hash",
            "contains $DOLLAR and ${VAR}",
            "jdbc:postgresql://localhost:5432/db?ssl=true&user=admin",
            "say \"hello\" and 'world'",
            r#"C:\Users\dev\new\path"#,
            "mixed \"quotes\" # $ = \\ end ",
        ];
        for val in values {
            let line = serialize_env_entry("TEST_KEY", val).expect("serialize should succeed");
            let (parsed_k, parsed_v) = parse_env_line(&line).expect("parse should succeed");
            assert_eq!(parsed_k, "TEST_KEY");
            assert_eq!(parsed_v, val, "round-trip mismatch for line: {line}");
        }
    }

    // --- L5: Shared env merge semantics ---

    #[test]
    fn vault_overrides_default() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("vault.db");
        let schema_path = temp.path().join(".env.schema");
        std::fs::write(&schema_path, "PORT=8080\n").unwrap();

        let client = VaultClient::open(&db_path, "proj", "default", "pass").unwrap();
        client.set("PORT", "9090").unwrap();

        let map = crate::cli::run::build_env_map(
            &db_path,
            "proj",
            "default",
            "pass",
            Some(&schema_path),
            true,
        )
        .unwrap();
        assert_eq!(map.get("PORT").map(String::as_str), Some("9090"));
    }

    #[test]
    fn default_used_when_vault_absent() {
        let temp = tempdir().unwrap();
        let db_path = temp.path().join("vault.db");
        let schema_path = temp.path().join(".env.schema");
        std::fs::write(&schema_path, "APP_ENV=development\nEMPTY_KEY=\n").unwrap();

        let _client = VaultClient::open(&db_path, "proj", "default", "pass").unwrap();

        let map = crate::cli::run::build_env_map(
            &db_path,
            "proj",
            "default",
            "pass",
            Some(&schema_path),
            true,
        )
        .unwrap();
        assert_eq!(map.get("APP_ENV").map(String::as_str), Some("development"));
        assert!(!map.contains_key("EMPTY_KEY"));
    }

    // --- L6 / L7 / L8: Policy laws & filesystem enforcement ---

    #[test]
    fn force_never_overrides_invalid_schema() {
        for platform in [Platform::Unix, Platform::Windows] {
            for target in [
                TargetKind::StdoutTtyOrPipe,
                TargetKind::StdoutRegularFile,
                TargetKind::FileTarget {
                    is_symlink: false,
                    is_blocked_dir: false,
                    git: GitStatus::Ignored,
                    perm_ok: true,
                },
            ] {
                assert!(!can_export_target(platform, target, false, false));
                assert!(!can_export_target(platform, target, false, true));
            }
        }
    }

    #[test]
    fn force_never_overrides_symlink() {
        for platform in [Platform::Unix, Platform::Windows] {
            for git in [
                GitStatus::Ignored,
                GitStatus::Untracked,
                GitStatus::Tracked,
                GitStatus::Unknown,
                GitStatus::NotARepo,
            ] {
                let target = TargetKind::FileTarget {
                    is_symlink: true,
                    is_blocked_dir: false,
                    git,
                    perm_ok: true,
                };
                assert!(!can_export_target(platform, target, true, false));
                assert!(!can_export_target(platform, target, true, true));
            }
        }
    }

    #[test]
    fn force_never_overrides_blocked_dir() {
        for platform in [Platform::Unix, Platform::Windows] {
            for git in [
                GitStatus::Ignored,
                GitStatus::Untracked,
                GitStatus::Tracked,
                GitStatus::Unknown,
                GitStatus::NotARepo,
            ] {
                let target = TargetKind::FileTarget {
                    is_symlink: false,
                    is_blocked_dir: true,
                    git,
                    perm_ok: true,
                };
                assert!(!can_export_target(platform, target, true, false));
                assert!(!can_export_target(platform, target, true, true));
            }
        }
    }

    #[test]
    fn force_never_overrides_tracked() {
        for platform in [Platform::Unix, Platform::Windows] {
            let target = TargetKind::FileTarget {
                is_symlink: false,
                is_blocked_dir: false,
                git: GitStatus::Tracked,
                perm_ok: true,
            };
            assert!(!can_export_target(platform, target, true, false));
            assert!(!can_export_target(platform, target, true, true));
        }
    }

    #[test]
    fn stdout_regular_file_refused() {
        for platform in [Platform::Unix, Platform::Windows] {
            assert!(!can_export_target(
                platform,
                TargetKind::StdoutRegularFile,
                true,
                false
            ));
            assert!(!can_export_target(
                platform,
                TargetKind::StdoutRegularFile,
                true,
                true
            ));
        }

        #[cfg(unix)]
        {
            use std::os::fd::AsFd;
            let temp = tempdir().unwrap();
            let reg_path = temp.path().join("redirected.env");
            let reg_file = std::fs::File::create(&reg_path).unwrap();
            assert!(check_fd_not_regular_file(reg_file.as_fd()).is_err());

            let (_reader, writer) = std::io::pipe().unwrap();
            assert!(check_fd_not_regular_file(writer.as_fd()).is_ok());
        }
    }

    #[test]
    fn perm_required_all_platforms() {
        for platform in [Platform::Unix, Platform::Windows] {
            for git in [
                GitStatus::Ignored,
                GitStatus::Untracked,
                GitStatus::Tracked,
                GitStatus::Unknown,
                GitStatus::NotARepo,
            ] {
                let target = TargetKind::FileTarget {
                    is_symlink: false,
                    is_blocked_dir: false,
                    git,
                    perm_ok: false,
                };
                assert!(!can_export_target(platform, target, true, false));
                assert!(!can_export_target(platform, target, true, true));
            }
        }
    }
}
