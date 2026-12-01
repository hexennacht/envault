# 1. Java and JetBrains Integration Architecture

Date: 2026-11-10

## Status

Accepted

## Context

We need to support Java projects in `envault`.
Developers run Java applications in JetBrains IntelliJ IDEA.
These applications read configurations from `application.properties` or `application.yml`.
Teams use `.env.schema` files to define and validate expected environment variables.
We need an integration method that provides debugging support without security risks.

## Decision

We adopt a two-tier integration strategy:

1. **Inner-loop development in JetBrains IDEA:**
   Use ephemeral `.env.local` files loaded by native JetBrains environment file support.
   Developers must add `.env.local` to `.gitignore`.
   Developers must set file permissions to `0600`.
   We will add an `envault export` command to generate this file safely.

2. **Automated and terminal builds:**
   Use the existing `envault run -- <command>` process wrapper for command-line runs and CI pipelines.

3. **Explicit rejections:**
   - We reject direct injection into `.run/*.run.xml` files. JetBrains tracks this directory in version control. Direct injection creates a credential leak hazard.
   - We reject Java agents and JVM runtime extensions. They add substantial maintenance overhead across Java releases.

4. **Project detection:**
   We will update `src/project/detector.rs` to recognize Java project markers:
   `pom.xml`, `build.gradle`, and `build.gradle.kts`.

## Consequences

### Positive
- Breakpoints, hot reloading, and IDE profilers function normally in IntelliJ IDEA.
- Zero risk of committing secrets through `.run` configuration files.
- `envault` remains a single compiled binary without Java runtime dependencies.
- Java build tools work with schema validation and process injection.

### Negative
- Requires a decrypted file on disk during local development.
- Developers must maintain `.gitignore` rules to prevent file leaks.
