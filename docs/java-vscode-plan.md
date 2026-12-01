# Plan: Running Java 17+ / 21+ Projects with `envault` in Visual Studio Code

Status: Reviewed by Committee (Converged Consensus Ready for Implementation)
Date: 2026-12-01
Related: [Java and JetBrains Integration](./java-jetbrains-integration.md), [ADR-0001](./adr/0001-java-jetbrains-integration.md)

## 1. Objective

Enable `envault` to configure, validate, run, and debug Java projects (Java **17+** and **21+**) inside **Visual Studio Code**, fixing underlying keychain, headless-password, project-detection, and export-safety blockers first, while enforcing core invariants in **Bend** ([LAWS.bend](../LAWS.bend) and [PROOF.bend](../PROOF.bend)).

---

## 2. P0 Blockers Discovered During Committee Review

Codebase verification exposed five P0 blockers that **must** be fixed before adding VS Code/Java features:

1. **OS keychain does not persist across processes ([Cargo.toml](../Cargo.toml#L23), [src/vault/keychain.rs](../src/vault/keychain.rs#L19-L53))**
   - `Cargo.toml` specifies `keyring = "3"` with no platform features (`Cargo.lock` links only `log` and `zeroize`), selecting the in-memory mock store. Every VS Code `preLaunchTask` would prompt for the master password.
   - Enabling `apple-native`, `windows-native`, and `sync-secret-service` (`crypto-rust` for Linux `aarch64` cross-compilation in [release.yml](../.github/workflows/release.yml)) exposes two further bugs in [src/vault/mod.rs](../src/vault/mod.rs#L75-L86):
     1. `VaultClient::open()` caches the derived key **before** verifying it can decrypt anything (so one typo poisons the OS keychain until manually deleted).
     2. Keychain accounts use `project` only, colliding across separate `--db` vaults with the same project name.
   - **Fix**: Enable platform `keyring` features + `crypto-rust`, scope cache key by `project + hash(vault salt)` (or verify decryption first), add per-project lazy key verification (`vault_meta` check entry or decrypting an existing secret before `store_key`), add `envault lock`, emit a one-time `stderr` warning when keychain is unavailable (headless CI/Remote-SSH/WSL), and isolate unit tests with a mock keyring builder so tests never mutate the developer's real Keychain.

2. **Silent non-TTY default password ([src/cli/mod.rs](../src/cli/mod.rs#L177-L198))**
   - When `!stdin().is_terminal()`, `resolve_password()` silently returns `"envault-default-password"`, and `VaultClient::open()` caches the derived key.
   - **Fix**: Restrict `"envault-default-password"` to `#[cfg(test)]` (or an explicit test-only gate). In production, fail closed with an actionable error (`"run envault unlock in a terminal first"`), add `--non-interactive`, configure VS Code tasks with `"presentation": { "reveal": "always", "focus": true }`, and explicitly forbid `ENVAULT_PASSWORD` / `ENVAULT_KEY` in committed `.vscode/tasks.json` or `.vscode/settings.json`.

3. **Directory-first detection breaks marker-order assumptions ([src/project/detector.rs](../src/project/detector.rs#L30-L43))**
   - `detect_project()` walks ancestors bottom-up and returns on the *first* matching directory regardless of `MARKERS` order. Simply reordering `.envault` or `settings.gradle` inside `MARKERS` does **not** solve multi-module Maven/Gradle root detection, and adding `pom.xml`/`build.gradle` can silently shift vault namespaces in polyglot monorepos (e.g., `repo/package.json` + `repo/backend/pom.xml`).
   - **Fix**: Redesign `detect_project()` into **2 passes**:
     - Pass 1: closest ancestor containing `.envault` (always overrides nearer build markers).
     - Pass 2: closest ancestor containing a build marker (`Cargo.toml`, `package.json`, `go.mod`, `pom.xml`, `settings.gradle.kts`, `settings.gradle`, `build.gradle.kts`, `build.gradle`).
   - Document a migration note for polyglot monorepos (create a root `.envault` to pin the shared namespace) and expose the matched marker on `ProjectInfo`.

4. **`export --validate` to `stdout` would corrupt `.env.local` ([src/cli/validate.rs](../src/cli/validate.rs#L116-L132))**
   - `handle_validate()` prints `"No .env.schema found..."` and the table to `stdout`.
   - **Fix**: `export --validate` and `run --validate` must call `parse_schema_file` + `validate` directly and emit diagnostics exclusively to `stderr` before touching any output file.

5. **Eager vault unlock before subcommand dispatch ([src/cli/mod.rs](../src/cli/mod.rs#L306-L310))**
   - `run_cli()` unlocks the vault before matching `command`, forcing non-vault commands (`envault java check`, `envault vscode init`) to prompt for a password and initialize `~/.config/envault/`.
   - **Fix**: Resolve DB/password lazily inside vault-requiring subcommands only.

---

## 3. Target Architecture (VS Code + Java 17+ / 21+)

In both **Java 17** and **Java 21+**, JPMS encapsulates `java.base/java.lang`, blocking safe in-JVM `System.getenv()` mutation. `envault` uses two complementary injection tiers aligned with [ADR-0001](./adr/0001-java-jetbrains-integration.md):

1. **Tier 1 — Terminal & VS Code Tasks (`envault run -- ...`)**
   - Injects secrets directly into child process memory for `./mvnw spring-boot:run`, `./gradlew bootRun`, `./mvnw test`, `./gradlew test`, or `java -jar ...`.
   - Note: Process environments remain readable by same-user inspection (`/proc/<pid>/environ`, `ps eww`, heap dumps, Actuator `/env`, and long-lived Gradle daemons); document those caveats accurately.

2. **Tier 2 — VS Code F5 Debugging & Java Test Runner (`envFile` + `.env.local`)**
   - `.vscode/launch.json` (`vscjava.vscode-java-debug`) uses `"envFile": "${workspaceFolder}/.env.local"` and `"preLaunchTask": "envault: export .env.local"` (never inline `"env"` secrets).
   - `.vscode/settings.json` (`vscjava.vscode-java-test`) uses `"java.test.config": { "envFile": "${workspaceFolder}/.env.local" }` (wire `preLaunchTask` in `java.test.config` only if verified in the extension schema; otherwise document running the export task after rotating secrets).
   - **Persistent git-ignored `.env.local` (`0600`)**: Do **not** attach an automatic `postDebugTask` delete, because deleting `.env.local` after F5 breaks subsequent Test Explorer gutter runs. Provide an opt-in `envault: clean .env.local` task instead, and recommend `.dockerignore` + keeping workspaces outside iCloud/Dropbox synced folders.

3. **Spring Boot `application.properties` / `application.yml`**
   - Keep `${ENV_VAR}` placeholders (or Spring Boot relaxed binding `SPRING_DATASOURCE_URL`) inside committed `application.properties` / `application.yml`.
   - **Cut `--format properties|yaml|json|shell` from v1** (ship `--format env` only, matching ADR-0001): Spring Boot does not relaxed-bind `UPPER_SNAKE` keys inside `.properties`/`.yaml` files, and OS env vars from Tier 1 / Tier 2 already take precedence.

---

## 4. Formal Specification & Proofs in Bend (`LAWS.bend` / `PROOF.bend`)

Per [AGENTS.md](../AGENTS.md):
- Keep invariant laws in [LAWS.bend](../LAWS.bend), pure models in [envault_java.bend](../envault_java.bend), and proofs in [PROOF.bend](../PROOF.bend).
- Gate every commit on `bend PROOF.bend` (prints `ALL PROOFS CHECK`), and add `bend PROOF.bend` to [release.yml](../.github/workflows/release.yml) CI (`--verdict` once Lean `v4.34.0` is installed in CI).
- Bridge every law in `LAWS.bend` to a 1:1 named Rust unit test exhaustive over small domains.
- **Rust sequential I/O note**: Small config/file operations take microseconds while Argon2 dominates; keep Rust I/O sequential rather than spawning `std::thread::scope` threads for tiny reads. Bend parallelism is modeled via associative monoid tree folds:

### Laws Enforced in `LAWS.bend` (`ALL PROOFS CHECK`)
- **L1 (Two-pass detection)**: `envault_ancestor_wins`, `detect_closest_build_when_no_envault`.
- **L2 (Path normalization & blocked dirs)**: `guard_normalize_invariant`, `resources_dotdot_blocked`, `build_outputs_blocked` (`**/src/*/resources/**`, `target/`, `build/`, `out/`, `bin/`).
- **L3 (Key charset & `.env` round-trip)**: `digit_start_key_rejected`, `bad_char_key_rejected`, `newline_val_rejected`, `env_val_roundtrip`.
- **L4 (Scaffold non-interference)**: `scaffold_noninterference` (VS Code templates never depend on vault secrets).
- **L5 (Shared env merge)**: `vault_overrides_default`, `default_used_when_vault_absent`.
- **L6 / L7 / L8 (Atomic validation, non-bypassable guards, `fstat(1)`, permissions)**: `force_never_overrides_invalid_schema`, `force_never_overrides_symlink`, `force_never_overrides_blocked_dir`, `force_never_overrides_tracked`, `stdout_regular_file_refused`, `perm_required_all_platforms`.
- **L9 (Advisory Java 17+ bounds & quantified JDBC)**: `java17_project_accepted`, `java_below_17_rejected`, `java17_plus_project_accepted`, `java_project_monotone`, `jdbc_accepts_only_jdbc`, `url_rejects_jdbc`.
- **L10 (Parallel monoid folds)**: `parallel_checks_match_sequential`, `parallel_checks_match_list`, `parallel_errors_preserve_order` (`List<Nat>` error ordering), `parallel_markers_preserve_closest` (leftmost-ancestor `Maybe`).

---

## 5. Phased Implementation Plan

### Phase 0: Security & Foundation Prerequisites (Serial)
- [ ] Enable `keyring` platform features (`apple-native`, `windows-native`, `sync-secret-service` + `crypto-rust`) in [Cargo.toml](../Cargo.toml); move `tempfile` from `[dev-dependencies]` to `[dependencies]`.
- [ ] Scope keychain cache key by `project + hash(vault salt)`; verify decryption / per-project `vault_meta` check value before calling `store_key()`; warn once on `stderr` when keyring is unavailable; isolate tests with mock keyring.
- [ ] Add `envault lock` (clears OS keyring + `FALLBACK_KEYCHAIN`) and `--non-interactive`.
- [ ] Restrict `"envault-default-password"` fallback in `resolve_password()` to `#[cfg(test)]` / explicit test opt-in.
- [ ] Refactor `run_cli()` in [src/cli/mod.rs](../src/cli/mod.rs) for lazy per-command unlock.
- [ ] Clean up or align stale `docs/SPEC.md` / `docs/agents/*` references in [AGENTS.md](../AGENTS.md).

### Phase 1: 2-Pass Java Detection & `@type=jdbc` (Parallelizable Worker A)
- [ ] Update [src/project/detector.rs](../src/project/detector.rs) to 2-pass detection (Pass 1: `.envault`; Pass 2: build markers including `pom.xml`, `settings.gradle.kts`, `settings.gradle`, `build.gradle.kts`, `build.gradle`) and expose matched marker on `ProjectInfo`.
- [ ] Add `SchemaType::Jdbc` (`@type=jdbc`) to `src/schema/{types,parser,validator}.rs` validating `jdbc:<subprotocol>:<subname>` (non-empty subprotocol & subname, no whitespace), keeping `SchemaType::Url` strictly `http://` / `https://`.
- [ ] Add 1:1 Rust tests (`envault_ancestor_wins`, `detect_closest_build_when_no_envault`, `jdbc_accepts_only_jdbc`, `url_rejects_jdbc`).
- [ ] Update [java-jetbrains-integration.md](./java-jetbrains-integration.md) (`@type=jdbc` and `envault export --output .env.local`).

### Phase 2: Hardened `envault export --format env` & Shared Merge (Parallelizable Worker B)
- [ ] Extract shared `build_env_map(vault, schema)` used by both [src/cli/run.rs](../src/cli/run.rs) and `src/cli/export.rs`; surface schema parse errors loudly on `export` (and warn on `run`); add `--validate` and `--schema` flags (before `--`) on `Commands::Run`.
- [ ] Implement `src/cli/export.rs` (`--format env`, `--output <PATH>`, `--schema <PATH>`, `--validate`, `--force`):
  - **Validate before touching disk**; emit validation errors to `stderr` only (never call `handle_validate()`).
  - **`fstat(1)` / `FileType::is_file` stdout guard**: refuse stdout redirected to a regular file and direct to `--output` (allow TTY/pipes).
  - **Key & value safety**: enforce `^[A-Za-z_][A-Za-z0-9_]*$` keys; define and round-trip test against the `vscode-java-debug` `.env` grammar (refusing raw newlines and unrepresentable quoting/whitespace edge cases).
  - **Path & symlink guards**: reject final-component or parent symlinks (`symlink_metadata`); canonicalize parent and compare normalized components (case-insensitive on macOS/Windows) to block `**/src/*/resources/**` at any depth plus `target/`, `build/`, `out/`, `bin/`.
  - **Git 3-state guard (no custom `.gitignore` parser)**: `git ls-files --error-unmatch` (`tracked` = never allowed, even with `--force`), `git check-ignore -q` (`ignored` = ok; `untracked-not-ignored` / repo without `git` binary / outside repo = `--force` only).
  - **Atomic `0600` write**: `tempfile::NamedTempFile::new_in(parent)` (`O_CREAT | O_EXCL`, `0o600` on Unix) -> flush/sync -> `persist(output)`. Document explicit Windows owner-only ACL policy.
- [ ] Add 1:1 Rust tests matching `L2`, `L3`, `L5`, `L6`, `L7`, `L8` plus targeted edge-case tests (`0644 -> 0600`, symlink refusal, `config/../src/main/resources`, tracked-even-with-`--force`, newline key refusal, stdout-to-file refusal, failed `--validate` preserving existing file).

### Phase 3: Advisory `envault java check`, Create-If-Absent `vscode init`, & Docs (Wave 2)
- [ ] Add `envault java check [--min 17]` (advisory diagnostic, never blocks `export` or F5):
  - Read `java.specification.version` from `java -XshowSettings:properties -version` (handling macOS `/usr/bin/java` stub and `JAVA_TOOL_OPTIONS` lines), warn that VS Code / build toolchains may select a different JDK, and optionally run an advisory sequential regex check for `${UPPER_SNAKE_CASE(:default)?}` placeholders in `application.properties`/`application.yml` using `split_once(':')`.
- [ ] Add `envault vscode init [--dry-run]` (strictly create-if-absent, no JSONC merging, no `java.configuration.runtimes`, no `.env.schema` mutation, idempotent `.gitignore` line append, shared `include_str!` templates with docs, covered by `scaffold_noninterference`).
- [ ] Write `docs/java-vscode-integration.md` covering Extension Pack for Java (`vscjava.vscode-java-pack`), Java 17 project vs. JDK 21 JDT.LS setup, `launch.json` (`envFile`, `preLaunchTask`, per-module `options.cwd` for monorepos), `tasks.json` (`"reveal": "always", "focus": true`, opt-in `clean .env.local`), `java.test.config`, Dev Containers / Remote-SSH / WSL keyless notes, `.dockerignore`, and banning `ENVAULT_*` in committed files.

### Phase 4: Verification & CI Gate
1. `bend envault_java.bend --check-only && bend PROOF.bend` (`ALL PROOFS CHECK`, plus `--verdict` when Lean `v4.34.0` is available).
2. `cargo fmt --check`
3. `cargo clippy --all-targets -- -D warnings`
4. `cargo test` (including 1:1 Bend-law Rust tests).
5. CI updates in [.github/workflows/release.yml](../.github/workflows/release.yml): run `bend PROOF.bend` and add a `setup-java` (17 and 21) integration job.
