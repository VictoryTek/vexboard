# AGENTS.md
**VexBoard** — Self-hosted server dashboard (backend API + WASM frontend). Languages: Rust (stable, edition 2021). Frameworks: Axum 0.8 (backend REST/SSE API), Leptos 0.8 CSR (frontend WASM), Trunk (WASM bundler). Package manager(s): Cargo (workspace resolver v2).

## Commands

Build:
- `cargo build --release --bin vexboard-server` — backend native binary (safe, single target)
- `cd crates/vexboard-frontend && trunk build --release` — WASM frontend bundle (requires Trunk CLI + `wasm32-unknown-unknown` target installed; see Forbidden commands if not confirmed)

Test:
- `cargo fmt --all -- --check` — formatting check
- `cargo clippy --workspace -- -D warnings` — lint check
- `cargo test -p vexboard-server` — server-side unit and integration tests (scoped to avoid the WASM-only frontend crate)
- `cargo audit --ignore RUSTSEC-2023-0071` — security audit (if cargo-audit is installed)

Preflight (final gate): `bash scripts/preflight.sh` (Linux/macOS) or `powershell -File scripts/preflight.ps1` (Windows)
Fast verify (also run by the Stop hook): `cargo clippy --workspace -- -D warnings && cargo test -p vexboard-server`

## Repository

- Key directories:
  - `crates/vexboard-server/src/` — Axum backend (API routes, DB, metrics SSE, Docker/systemd discovery, PAM auth)
  - `crates/vexboard-frontend/src/` — Leptos WASM frontend (components, pages)
  - `config/` — TOML configuration (`default.toml`; overrides via env vars prefixed `VEXBOARD_`)
  - `scripts/` — `preflight.sh` and `preflight.ps1`, plus git hook installers
  - `crates/vexboard-frontend/dist/` — Trunk build output (gitignored, served as static assets)
- Architecture: Cargo workspace monorepo — native Axum server binary + client-side-rendered Leptos WASM app; server embeds compiled frontend assets at runtime; real-time metrics via SSE; SQLite (sqlx) for persistence; systemd discovery via zbus; Docker/Podman via bollard
- Constraints:
  - Workspace layout: the `vexboard-frontend` crate targets `wasm32-unknown-unknown`; always scope backend builds with `--bin vexboard-server` and tests with `-p vexboard-server`
  - Toolchain: Trunk CLI and the `wasm32-unknown-unknown` target are not part of a standard Rust install
  - OS-specific feature: `pam-auth` only compiles on Linux with `libpam-dev` present; do not enable it on Windows or in cross-platform CI steps
  - Disk: Docker multi-stage builds add ~2–4 GB of disk per run
  - CI: GitHub Actions (`.github/workflows/ci.yml`: fmt, clippy, tests, release build, Trunk build, cargo audit, GHCR publish on push); developer works on both Windows and Linux

### Project-specific rules

- Security audit uses `cargo audit`; RUSTSEC-2023-0071 (rsa via sqlx-macros) is intentionally ignored — the workspace uses SQLite only and rsa is never in the runtime binary.
- The test binary may exit with SIGSEGV (signal 11) in environments where D-Bus is unavailable (zbus initialises at process start); this is a known pre-existing environment issue, not an application bug — treat it as a warning, not a failure, when compilation succeeds.

## Forbidden commands

Never run these. Settings block them where possible.

- `cargo build` (bare, no `--bin` flag) — reason: builds all workspace members; vexboard-frontend is WASM-only and cannot compile for the native target, causing hard build failure. Use instead: `cargo build --release --bin vexboard-server`
- `cargo build --workspace` — reason: same as above; attempts native compilation of the WASM-only frontend crate. Use instead: `cargo build --release --bin vexboard-server`
- `cargo build --release` (bare, no `--bin` flag) — reason: same workspace-wide native compilation failure. Use instead: `cargo build --release --bin vexboard-server`
- `cargo test --all-targets` — reason: includes wasm-bindgen-dependent frontend code that cannot be compiled or linked for native test runners. Use instead: `cargo test -p vexboard-server`
- `docker build` (ad-hoc) — reason: multi-stage build pulls large Alpine images and compiles two full release artifacts; excessive disk and time cost for routine validation; use the targeted backend build instead. Use instead: `cargo build --release --bin vexboard-server`
- `trunk build` or `trunk serve` (unless Trunk CLI and the `wasm32-unknown-unknown` target are confirmed installed on the machine) — reason: Trunk and the WASM target are not part of a standard Rust install; running without them will fail silently or with unhelpful errors. Use instead: check `command -v trunk` and `rustup target list --installed` first, or ask the user

## How to work

State the task's tier in one line before starting. If it fits two, use the larger.

- **Tier 1 — ask or explore** (questions, reading code, anything that changes no files): just answer.
- **Tier 2 — standard change** (bug fix, small feature, config or docs change, tests; a few files, no new dependency, no change to a public interface, schema, or build/CI config).
- **Tier 3 — major change** (new dependency; many files or modules; public interface, schema, or migration; security-sensitive code; build, CI, or deploy config; hard to reverse): plan mode, and **wait for approval** before editing.

For Tier 2 and 3, and whenever a workflow skill runs, load the `land` skill before the first edit: it holds the steps, the git and GitHub rules, review, merging, and commit text. If it is not installed, say so and stop at an open pull request. The user can ask for more or less process ("just do it", "full process"); forbidden commands, verification, review, and the merge rules still apply.

The git guard hook is for accidents: add no rules or parsing to it for contrived bypasses.

Merge policy: ask before merging, then merge when the `land` skill's merge rules hold. To make a human click merge instead, change this line to "Merge policy: stop at an open pull request."

## Agent skills

### Issue tracker

GitHub Issues on `VictoryTek/vexboard`, via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default five labels: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one root `GLOSSARY.md` + `docs/adr/` (created lazily). See `docs/agents/domain.md`.
