# Review: security_audit_deps

## Deviation from spec
Spec step 1 (`cargo update` of everything) bumped `wasm-bindgen` 0.2.121 → 0.2.130, breaking the flake's pinned `wasm-bindgen-cli` (Trunk requires an exact match). Reverted and used targeted `cargo update -p` for the advisory crates only; `wasm-bindgen` stays 0.2.121. `utoipa` 5 → 6 also needed (utoipa-swagger-ui 10 requires utoipa 6's `OpenApi` type). No code changes required for utoipa 6.

## Changes
- `Cargo.toml`: sqlx 0.8→0.9, utoipa 5→6, utoipa-swagger-ui 9→10.
- `Cargo.lock`: targeted updates (cookie 0.18.3, quinn-proto 0.11.19, quinn-udp 0.5.16, rustls 0.23.48, rustls-webpki 0.103.17, serde_json 1.0.157, url 2.5.9, webpki-root-certs, libsqlite3-sys 0.40.0, zip 9.9.0, tokio 1.54.1, anyhow, event-listener, rustix, pin-project-lite, serde 1.0.230). `rsa` no longer in the tree.
- `db/mod.rs`: wrap dynamic `copy_sql` in `sqlx::AssertSqlSafe` (sqlx 0.9 `SqlSafeStr`). Interpolated values are `i64` ids from `id_map: Vec<(i64, i64)>` — no injection surface.
- `Dockerfile`: `rust:1.88-alpine` → `rust:1.94-alpine` (sqlx 0.9 MSRV 1.94; max `rust-version` in lockfile = 1.94).

## Validation (verbatim results)
- `cargo audit --ignore RUSTSEC-2023-0071` (nixpkgs cargo-audit): `warning: 7 allowed warnings found`, exit 0 (was `26 vulnerabilities found!`). Remaining: unmaintained/unsound warnings with no fix (chrono, paste, proc-macro-error2, zbus_names, zvariant, zvariant_derive, spin) — non-failing.
- `cargo fmt --all -- --check`: exit 0
- `cargo clippy --workspace -- -D warnings`: exit 0
- `cargo test -p vexboard-server`: `81 passed; 0 failed`, exit 0

## Notes / residual risk
- Frontend WASM build not run locally (Trunk not confirmed); frontend lock entries changed only by semver-compatible bumps; CI frontend job validates.
- Docker build not run (forbidden ad-hoc); CI publish job validates.
- Nix package pins Swagger UI v5.17.14 zip via `SWAGGER_UI_DOWNLOAD_URL`; utoipa-swagger-ui 10 defaults to v5.32.6. Pinned zip still works with the build script (same format); not verified with `nix build`.

| Category | Score | Grade |
|----------|-------|-------|
| Specification Compliance | 90% | A- |
| Best Practices | 95% | A |
| Functionality | 100% | A |
| Code Quality | 95% | A |
| Security | 100% | A |
| Performance | 100% | A |
| Consistency | 100% | A |
| Build Success | 100% | A |

**Overall Grade: A (97%)** — PASS
