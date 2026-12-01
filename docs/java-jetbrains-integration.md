# Java and JetBrains Integration

This document describes how to use `envault` with Java projects in JetBrains IDEs.
It applies to applications that use `application.properties` or `application.yml` with `.env.schema`.

## Overview

Java applications resolve configuration from environment variables and property files.
Spring Boot gives higher priority to operating system environment variables than to configuration files.
JetBrains IntelliJ IDEA can inject environment variables into child processes during run and debug sessions.

## Comparison of Integration Methods

We evaluated four integration methods:

| Method | Security Level | Developer Workflow | Maintenance Cost | Status |
|---|---|---|---|---|
| A. Command Line Wrapper (`envault run`) | High (process memory only) | Terminal execution only | Low | Supported |
| B. JetBrains Run Configuration XML | Unacceptable (disk leak) | Seamless in IDE | High | Rejected |
| C. Ephemeral `.env.local` File | Good (local file with restricted permissions) | Seamless in IDE | Low | Recommended |
| D. Java Agent or Custom Starter | High (process memory only) | Automatic in IDE | High | Rejected |

### Method Analysis

#### Method A: Command Line Wrapper
You launch the application from the terminal:
```bash
envault run -- ./mvnw spring-boot:run
```
- **Advantages:** Zero secrets written to disk. The secrets exist only in process memory.
- **Disadvantages:** The JetBrains debugger cannot attach automatically. Breakpoints and IDE dashboards do not work without remote debug flags.

#### Method B: Modify Run Configuration XML Files
You write secrets directly into `.run/<name>.run.xml` files.
- **Warning:** Do not use this method.
- **Reason:** JetBrains designs the `.run/` directory for version control sharing. Committing these files leaks plaintext secrets to Git history.

#### Method C: Ephemeral Local Environment File (Recommended)
You export secrets to an untracked `.env.local` file.
IntelliJ IDEA loads this file during process execution.
- **Advantages:** Breakpoints, gutter icons, and Spring Boot dashboards work normally.
- **Disadvantages:** Requires an unencrypted file on disk. You must add the file to `.gitignore`.

#### Method D: Java Agent or Custom Library
You inject secrets using a Java Virtual Machine agent or a Spring Boot extension.
- **Disadvantages:** Requires maintaining a separate Java library. Java module boundaries in Java 17 and newer restrict environment mutation.

---

## Required envault Enhancements

To support Java projects completely, `envault` requires two updates:

1. **Add Java project markers to project detection:**
   `src/project/detector.rs` already detects `pom.xml`, `settings.gradle.kts`, `settings.gradle`, `build.gradle.kts`, and `build.gradle`.
   Detection runs in two passes: the closest ancestor with `.envault` wins, then the closest ancestor with any build marker.

2. **Add an export command:**
   Add `envault export [--format env]` to write validated secrets to standard output.

---

## Step-by-Step Integration Procedure

Follow these steps to configure a Java project with `envault` and IntelliJ IDEA.

### Step 1: Define the Schema
Create a `.env.schema` file in the project root directory:

```properties
# Database connection URL
# @required
# @type=jdbc
SPRING_DATASOURCE_URL=

# Database user password
# @required
# @sensitive
SPRING_DATASOURCE_PASSWORD=
```

### Step 2: Configure the Application
Spring Boot maps uppercase environment variables to properties automatically.
For example, `SPRING_DATASOURCE_URL` sets `spring.datasource.url`.

Alternatively, use placeholder syntax in `application.yml`:

```yaml
spring:
  datasource:
    url: ${SPRING_DATASOURCE_URL}
    password: ${SPRING_DATASOURCE_PASSWORD}
```

Or in `application.properties`:

```properties
spring.datasource.url=${SPRING_DATASOURCE_URL}
spring.datasource.password=${SPRING_DATASOURCE_PASSWORD}
```

### Step 3: Store the Secrets
Store the secrets in the encrypted vault:

```bash
envault set SPRING_DATASOURCE_URL="jdbc:postgresql://localhost:5432/mydb"
envault set SPRING_DATASOURCE_PASSWORD="secret_password"
```

Verify that the stored values satisfy the schema:

```bash
envault validate
```

### Step 4: Export to a Local Environment File
Add `.env.local` to `.gitignore`:

```bash
echo ".env.local" >> .gitignore
```

Export the decrypted secrets to `.env.local`:

```bash
envault export --output .env.local
```

`--output` sets the file mode to `0600` atomically.
`envault export` refuses to write to a regular file through a stdout redirect, so always use `--output`.

### Step 5: Configure IntelliJ IDEA
1. Open IntelliJ IDEA.
2. Open the **Run/Debug Configurations** dialog.
3. Select your application configuration.
4. Locate the **Environment variables** field.
5. Click the folder icon next to the field.
6. Select `.env.local`.
7. Click **Apply** and then **OK**.

You can now start and debug the application from IntelliJ IDEA.
Breakpoints, hot reload, and profiler tools operate normally.
