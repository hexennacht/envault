# Java and Visual Studio Code Integration

This guide covers using `envault` to configure, validate, run, and debug **Java 17+ and 21+** projects in **Visual Studio Code**.

---

## 1. Prerequisites & JDK Setup

### VS Code Extensions
Install the **Extension Pack for Java** (`vscjava.vscode-java-pack`), which bundles:
- Language Support for Java (Eclipse JDT.LS)
- Debugger for Java (`vscjava.vscode-java-debug`)
- Test Runner for Java (`vscjava.vscode-java-test`)
- Maven and Gradle integrations

`envault vscode init` adds `"vscjava.vscode-java-pack"` to `.vscode/extensions.json` automatically.

### Java 17+ Target Project vs. JDK 21+ Tooling
- **Application target**: Your Maven/Gradle project can compile and run on **Java 17+** (or **21+**).
- **Language server tooling**: Eclipse JDT.LS requires **JDK 21+** to run the language server itself, even when your project's `source`/`target` is Java 17.
- **Portable workspace config**: `envault vscode init` intentionally does **not** write machine-local `java.configuration.runtimes` paths into `.vscode/settings.json`. Configure local JDK paths in VS Code User Settings or via Maven/Gradle Toolchains.

Run the advisory check at any time:

```bash
envault java check           # Advisory Java 17+ check + Spring placeholder scan
envault java check --min 21  # Enforce JDK 21+ (exits non-zero if missing or older)
```

`envault java check` checks `$JAVA_HOME/bin/java` (falling back to `PATH`), parses `java.specification.version`, and scans Spring configuration files for `${UPPER_SNAKE_CASE}` placeholders. Note that VS Code F5 launch configurations, Maven Toolchains, or Gradle Toolchains may select a different JDK than the one on your shell `PATH`.

### Advisory Scope of `envault java check`

The check is advisory. Without `--min`, it always exits 0. It never blocks `envault export` and it never blocks an F5 session. With `--min`, it exits non-zero when no Java Development Kit is found, or when the detected major version is below the minimum.

The placeholder scan reads these files when they exist:

- `src/main/resources/application.properties`, `application.yml`, `application.yaml`
- `config/application.properties`, `application.yml`, `application.yaml`

The scan accepts only `UPPER_SNAKE_CASE` names. It ignores the standard variables `PATH`, `HOME`, `USER`, `PWD`, `JAVA_HOME`, `PID`, `TMPDIR`, `SHELL`, `LANG`, and `TERM`. Spring expressions such as `${server.port}` and `${random.uuid}` do not appear in the report.

A default value uses the first colon as the separator. `${DB_URL:jdbc:postgresql://localhost:5432/app}` keeps the complete JDBC URL as the default.

---

## 2. Schema & Spring Boot Placeholders

Define expected secrets, JDBC connection strings, and MongoDB URIs in `.env.schema`:

```properties
# Primary SQL database connection string
# @required
# @type=jdbc
SPRING_DATASOURCE_URL=

# Database password
# @required
# @sensitive
SPRING_DATASOURCE_PASSWORD=

# MongoDB connection URI (supports mongodb:// and mongodb+srv://)
# @type=mongodb @sensitive
SPRING_DATA_MONGODB_URI=mongodb://localhost:27017/app

# Optional Kafka brokers with local fallback
KAFKA_BROKERS=localhost:9092
```

Reference them in `src/main/resources/application.properties` or `application.yml` using `${UPPER_SNAKE_CASE}` placeholders (or rely on Spring Boot relaxed binding, where `SPRING_DATASOURCE_URL` overrides `spring.datasource.url` and `SPRING_DATA_MONGODB_URI` overrides `spring.data.mongodb.uri`):

```properties
spring.datasource.url=${SPRING_DATASOURCE_URL}
spring.datasource.password=${SPRING_DATASOURCE_PASSWORD}
spring.data.mongodb.uri=${SPRING_DATA_MONGODB_URI:mongodb://localhost:27017/app}
spring.kafka.bootstrap-servers=${KAFKA_BROKERS:localhost:9092}
```

```yaml
spring:
  datasource:
    url: ${SPRING_DATASOURCE_URL}
    password: ${SPRING_DATASOURCE_PASSWORD}
  data:
    mongodb:
      uri: ${SPRING_DATA_MONGODB_URI:mongodb://localhost:27017/app}
  kafka:
    bootstrap-servers: ${KAFKA_BROKERS:localhost:9092}
```

OS environment variables injected by `envault` take precedence over property files, so `envault export` ships `--format env` only.

Store values in the vault and validate them:

```bash
envault set SPRING_DATASOURCE_URL="jdbc:postgresql://localhost:5432/app"
envault set SPRING_DATASOURCE_PASSWORD="local-dev-password"
envault validate
```

---

## 3. Injection Tiers: Tier 1 vs. Tier 2

Because Java 17+ and 21+ encapsulate `java.base/java.lang`, in-JVM `System.getenv()` mutation is blocked. `envault` provides two complementary tiers:

| Tier | Mechanism | Disk Footprint | Best For |
|---|---|---|---|
| **Tier 1** | `envault run -- <cmd>` | None (process memory only) | Terminal builds, `./mvnw spring-boot:run`, `./gradlew bootRun`, CI |
| **Tier 2** | F5 `envFile` + `preLaunchTask` (`.env.local`, `0600`) | Git-ignored `.env.local` (`0600`) | VS Code F5 debugging, breakpoints, Test Runner for Java |

### Tier 1: Direct Process Injection (`envault run`)
```bash
envault run --validate -- ./mvnw spring-boot:run
envault run --validate -- ./gradlew bootRun
envault run -- ./mvnw test
```

> **Tier 1 Security Caveats**: Process environment variables remain readable by same-user inspection (`/proc/<pid>/environ`, `ps eww`), JVM heap dumps, Spring Boot Actuator `/env` endpoints if exposed, and long-lived Gradle daemons that retain environment state across invocations (pass `--no-daemon` when isolating sensitive runs).

### Tier 2: VS Code F5 Debugging & Test Explorer (`envault vscode init`)
Scaffold the workspace files (strictly **create-if-absent**; existing JSONC files are never parsed or modified):

```bash
envault vscode init --dry-run  # Preview planned changes
envault vscode init            # Create missing .vscode/*.json and update .gitignore
```

This creates:
1. **`.vscode/extensions.json`** — recommends `vscjava.vscode-java-pack`.
2. **`.vscode/launch.json`** — adds `"Run Java App (envault)"` (`"type": "java"`, `"request": "launch"`) with:
   - `"envFile": "${workspaceFolder}/.env.local"`
   - `"preLaunchTask": "envault: export .env.local"`
   - No inline `"env"` secrets.
3. **`.vscode/tasks.json`** — defines:
   - **`envault: export .env.local`**: runs `envault export --validate --output .env.local` with `"presentation": { "reveal": "always", "focus": true }`. VS Code reveals and focuses the terminal, so a first-run or locked-keychain password prompt is always visible.
   - **`envault: clean .env.local`**: opt-in cleanup task (`rm -f .env.local`, with a `cmd /c del` override for Windows).
   - **`envault: run (Maven)`** and **`envault: run (Gradle)`**: Tier 1 terminal tasks using `envault run -- ...`.
4. **`.vscode/settings.json`** — sets `"java.test.config": { "envFile": "${workspaceFolder}/.env.local" }`.
5. **`.gitignore`** — idempotently appends `.env.local` and `.env.*.local`.

Run `envault unlock` once in a terminal. The export task then finds the cached key in the OS keychain, and F5 works without a password.

---

## 4. Test Runner (`java.test.config`) & Cleanup Behavior

### Running Tests from VS Code Test Explorer
`.vscode/settings.json` configures Test Runner for Java with:

```json
{
  "java.test.config": {
    "envFile": "${workspaceFolder}/.env.local"
  }
}
```

Because Test Explorer gutter runs do **not** automatically trigger a `preLaunchTask`, whenever you first open the project or rotate/update secrets in the vault, run the **`envault: export .env.local`** task (or `envault export --validate --output .env.local` in a terminal) before clicking **Run Test** / **Debug Test**.

### Persistent `0600` `.env.local` & Opt-In Cleanup
`envault` intentionally does **not** attach an automatic `postDebugTask` to delete `.env.local` when an F5 debug session ends, because deleting `.env.local` after F5 would break subsequent Test Explorer runs.

Instead:
- `envault export --output .env.local` atomically writes `.env.local` with `0600` permissions (refusing symlinks, tracked files, `src/*/resources/`, and build output dirs).
- Run the **`envault: clean .env.local`** task from the Command Palette (`Tasks: Run Task`) whenever you want to remove `.env.local` from disk.

---

## 5. Monorepo Configuration (`options.cwd` & Per-Module `envFile`)

`envault` detects project namespaces in two passes:
1. Closest ancestor containing **`.envault`** (pins a shared vault namespace across subprojects).
2. Closest ancestor containing a build marker (`pom.xml`, `settings.gradle.kts`, `settings.gradle`, `build.gradle.kts`, `build.gradle`, etc.).

For multi-module repositories where each service exports its own `.env.local`, configure module-scoped tasks and launch entries:

In `.vscode/tasks.json`:
```json
{
  "label": "envault: export orders .env.local",
  "type": "shell",
  "command": "envault",
  "args": ["export", "--validate", "--output", ".env.local"],
  "options": {
    "cwd": "${workspaceFolder}/services/orders"
  },
  "presentation": {
    "reveal": "always",
    "focus": true
  },
  "problemMatcher": []
}
```

In `.vscode/launch.json`:
```json
{
  "type": "java",
  "name": "Run Orders Service (envault)",
  "request": "launch",
  "cwd": "${workspaceFolder}/services/orders",
  "envFile": "${workspaceFolder}/services/orders/.env.local",
  "preLaunchTask": "envault: export orders .env.local"
}
```

---

## 6. Keychain, Dev Containers, Remote-SSH, and WSL Caveats

- **Local desktop**: Run `envault unlock` once in a terminal to verify and cache the derived vault key in your OS keychain (macOS Keychain, Windows Credential Manager, or Linux Secret Service). Use `envault lock` to clear the cached key.
- **Dev Containers / Remote-SSH / WSL (keyless environments)**: When no OS keychain daemon is available, `envault` prints a one-time warning on `stderr` and cannot persist the key across processes.
  - Non-interactive invocations (`--non-interactive` or non-TTY shells without a cached key) fail closed rather than falling back to a default password.
  - The `envault: export .env.local` task uses `"reveal": "always"` and `"focus": true`. VS Code focuses the task terminal, so you can type the master password when the keychain is locked. You can also set `ENVAULT_PASSWORD` in the ephemeral terminal session before you run `envault`.

---

## 7. Security Hygiene Checklist

- **NEVER embed `ENVAULT_PASSWORD` or `ENVAULT_KEY` in committed VS Code files.** Keep `.vscode/launch.json`, `.vscode/tasks.json`, and `.vscode/settings.json` strictly free of master passwords, encryption keys, or inline `"env"` secrets.
- **Add `.env.local` and `.env.*.local` to `.dockerignore`** so `COPY . .` in a `Dockerfile` never bakes plaintext local secrets into container images:
  ```gitignore
  .env.local
  .env.*.local
  ```
- **Avoid cloud-synced folders**: Do not place repositories using `.env.local` inside iCloud Drive, Dropbox, OneDrive, or Google Drive synced directories, which would upload plaintext local secrets off-machine.
- **Never export into `src/*/resources/` or build directories**: `envault export` blocks `src/*/resources/`, `target/`, `build/`, `out/`, `bin/`, symlinks, and Git-tracked files even with `--force`.
