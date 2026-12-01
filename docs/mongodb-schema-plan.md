# Plan: MongoDB Connection String Support (`@type=mongodb`)

Status: Proposed (Plan & Formal Bend Laws Ready)
Date: 2026-12-02
Related: [Java + VS Code Plan](./java-vscode-plan.md), [Java + VS Code Integration](./java-vscode-integration.md)

## 1. Objective

Support MongoDB connection URIs (`mongodb://...` and `mongodb+srv://...`) in `envault` schema validation, `.env` export, Spring Data MongoDB / Java VS Code workflows, and formal Bend proofs (`LAWS.bend` / `PROOF.bend`).

---

## 2. Why Existing Types Do Not Work for MongoDB

- `@type=url` (`SchemaType::Url` in `src/schema/validator.rs`) strictly requires `http://` or `https://`.
- `@type=jdbc` (`SchemaType::Jdbc` in `src/schema/validator.rs`) strictly requires `jdbc:<subprotocol>:<subname>`.
- MongoDB drivers (Java `mongodb-driver-sync`, Spring Boot `spring-data-mongodb`, Quarkus, Node, Go) use `mongodb://...` and `mongodb+srv://...` URIs (e.g., `SPRING_DATA_MONGODB_URI=mongodb+srv://user:pass@cluster0.example.mongodb.net/app?retryWrites=true&w=majority`).

---

## 3. Design & Validation Rules

### Schema Type: `@type=mongodb` (`SchemaType::Mongodb`)
1. **Supported Schemes**:
   - `mongodb://...` (standard seedlist / standalone / replica set URI)
   - `mongodb+srv://...` (DNS SRV seedlist URI, e.g., MongoDB Atlas)
2. **Structural Validation (`validate_mongodb_uri`)**:
   - Must start with `mongodb://` or `mongodb+srv://`.
   - Must contain **no whitespace** anywhere in the URI.
   - Must have a **non-empty authority/host** (extract authority before the first `/`, `?`, or `#`; if `@` is present for `user:pass@host`, validate the host segment after the last `@` is non-empty).
   - For `mongodb+srv://`: the host segment must be a single hostname (no `,` multi-host list and no `:port` suffix, matching the MongoDB SRV URI specification).
   - Keep `SchemaType::Url` (`http://`/`https://`) and `SchemaType::Jdbc` (`jdbc:...`) strictly isolated from `SchemaType::Mongodb`.
3. **Export & Placeholder Compatibility**:
   - `envault export --format env` quotes MongoDB URIs containing `?`, `&`, `=`, `@`, `$` cleanly and round-trips via `serialize_env_entry` / `parse_env_line`.
   - `envault java check` placeholder scanner (`src/java/mod.rs`) splits `${SPRING_DATA_MONGODB_URI:mongodb://localhost:27017/mydb}` with `split_once(':')`, preserving the full default URI.

---

## 4. Formal Verification in Bend (`LAWS.bend` / `PROOF.bend`)

Before editing Rust code, extend [envault_java.bend](../envault_java.bend), [LAWS.bend](../LAWS.bend), and [PROOF.bend](../PROOF.bend) with:
- `SkMongodb{}` in `SchemaKind` and `MongoStd{}` / `MongoSrv{}` in `UrlScheme`.
- `is_valid_mongo_parts(is_srv, has_host, has_ws, srv_has_port_or_multi)`.
- Laws:
  - `mongodb_accepts_only_mongo_schemes`: `@type=mongodb` accepts iff scheme is `MongoStd{}` or `MongoSrv{}`.
  - `url_and_jdbc_reject_mongodb`: `@type=url` and `@type=jdbc` both reject `MongoStd{}` and `MongoSrv{}`.
  - `mongodb_requires_host`: empty host (`has_host = False{}`) is always rejected.
  - `mongodb_rejects_whitespace`: any whitespace (`has_ws = True{}`) is always rejected.
  - `mongodb_srv_rejects_port_or_multi`: `mongodb+srv://` with a port or multi-host (`srv_has_port_or_multi = True{}`) is always rejected.

---

## 5. Implementation Steps & Verification

1. Add Bend model, laws, and proofs (`bend PROOF.bend` -> `ALL PROOFS CHECK`).
2. Add `SchemaType::Mongodb` in `src/schema/types.rs`, `src/schema/parser.rs`, and `src/schema/validator.rs`, with 1:1 named Rust tests matching the Bend laws plus concrete `mongodb://` / `mongodb+srv://` valid and invalid URI cases.
3. Add round-trip export test in `tests/cli_export_test.rs` (Atlas `mongodb+srv://` URI with `=`, `&`, `@`, `$`) and Spring placeholder test in `tests/java_vscode_test.rs` (`${SPRING_DATA_MONGODB_URI:mongodb://localhost:27017/mydb}`).
4. Update [docs/java-vscode-integration.md](./java-vscode-integration.md) and [README.md](../README.md) with `@type=mongodb` and Spring Boot MongoDB (`SPRING_DATA_MONGODB_URI`) examples.
5. Run `bend envault_java.bend --check-only && bend PROOF.bend`, `rustfmt --edition 2024 --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --all-targets --all-features`.
