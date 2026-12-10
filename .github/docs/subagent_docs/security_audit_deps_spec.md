# Spec: Fix CI security audit (dependency advisories)

## Current state
CI run 48430572970 (commit 82da354) and 35890339093 failed the `Security audit` job:
`cargo audit --ignore RUSTSEC-2023-0071` → `26 vulnerabilities found!` (plus unmaintained/yanked warnings, which do not fail the job).

| Crate | Locked | Fix | Path |
|---|---|---|---|
| cookie | 0.18.1 | >=0.18.3 | semver-compatible |
| quinn-proto (8 advisories) | 0.11.15 | >=0.11.19 | semver-compatible (reqwest) |
| quinn-udp | 0.5.14 | >=0.5.16 | semver-compatible |
| rustls (4) | 0.23.40 | >=0.23.46 | semver-compatible |
| rustls-webpki | 0.103.13 | >=0.103.16 | semver-compatible |
| serde_json (3) | 1.0.149 | >=1.0.157 | semver-compatible |
| url | 2.5.8 | >=2.5.9 | semver-compatible |
| webpki-root-certs | 1.0.7 | >=1.0.10 | semver-compatible |
| libsqlite3-sys | 0.30.1 | >=0.39.0 | **breaking**: via sqlx 0.8 → needs sqlx 0.9 |
| zip (6) | 3.0.0 | >=9.0.0 | **breaking**: build-dep of utoipa-swagger-ui 9 → needs 10 |

## Proposed solution
1. Targeted `cargo update -p <crate>` for each advisory crate (a full `cargo update` bumps wasm-bindgen past the flake-pinned wasm-bindgen-cli 0.2.121).
2. Workspace `sqlx = "0.9"` (same features: sqlite, runtime-tokio, migrate, chrono, macros). Verified via Context7 (/transact-rs/sqlx CHANGELOG 0.9.0):
   - `query*()` now take `impl SqlSafeStr` (`&'static str` or `AssertSqlSafe(..)`); dynamic SQL (`db/mod.rs` `copy_sql = format!(..)`) must be wrapped in `sqlx::AssertSqlSafe`.
   - `RawSql` gains DB type param (call sites using `raw_sql(..).execute(pool)` should infer).
   - libsqlite3-sys now a range; Cargo picks latest supported (>=0.39 required).
   - MSRV 1.94.
3. Workspace `utoipa-swagger-ui = "10"` + `utoipa = "6"` (required by swagger-ui 10) — pulls patched zip.
4. Dockerfile builder `rust:1.88-alpine` → a toolchain >= highest `rust-version` in the new lockfile (sqlx needs 1.94). CI uses `stable`, unaffected.
5. Fix any compile errors from the major bumps with minimal edits.

## Out of scope
Unmaintained-only warnings with no fix (paste, proc-macro-error2, zbus_names/zvariant, chrono RUSTSEC-2026-0543 if not fixed by update) — they do not fail `cargo audit`. Not adding ignores.

## Validation (approved safe commands only)
- `cargo audit --ignore RUSTSEC-2023-0071` (installed via `cargo install cargo-audit --locked` if missing) → exit 0
- `cargo fmt --all -- --check`, `cargo clippy --workspace -- -D warnings`, `cargo test -p vexboard-server`, `cargo build --release --bin vexboard-server`
- `scripts/preflight.sh`

## Risks
- sqlx 0.9 behaviour changes (migration table/`Migrate` trait) — app uses `raw_sql` init scripts, not `sqlx::migrate!`; low risk. Tests cover DB paths.
- Frontend crate lockfile entries also refresh; frontend compiles to WASM only (CI `frontend` job validates; trunk not run locally unless installed).
- Docker image bump untested locally (ad-hoc docker build forbidden); CI publish job validates.
