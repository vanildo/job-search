# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Personal, local-first desktop job tracker: Tauri 2 (Rust) backend, SvelteKit (static adapter, Svelte 5 runes) frontend, SQLite storage (DuckDB optional). `README.md` holds the status table, phased plan, and mermaid architecture and sequence diagrams; update it when phases change.

## Commands

Run from the repo root unless noted.

- `npm install` once, then `npm run tauri dev` to launch the app (starts Vite and the Rust shell).
- `npm run check`: svelte-check and TypeScript. `npm run build`: static frontend into `build/`.
- Rust (run in `src-tauri/`): `cargo test`, `cargo check`.
- Single test: `cargo test parses_fixture` (matches by name substring), or `cargo test sources::` for a module.
- Default build uses bundled SQLite (about 30 s clean). DuckDB is opt-in via `--features duckdb-backend`; it compiles DuckDB's C++ from source, which takes 10+ minutes and is redone whenever the dependency set changes. Run those builds in the background.
- Env vars: `JOB_TRACKER_DB_BACKEND` (`sqlite` default, or `duckdb`) and `JOB_TRACKER_DB_PATH` (file path or `:memory:`; default is `jobs.sqlite` or `jobs.duckdb` in the app data dir).

## Architecture

- `src/routes/+page.svelte` is the main screen (kanban board, import-from-link form, resume and ATS panel). Settings live in `src/lib/settings/` (a dialog with left-side sections; add a section in `SettingsMenu.svelte`), and saved AI provider state is shared through `src/lib/ai.svelte.ts`. The UI talks to Rust only through `invoke(...)` with the command names registered in `src-tauri/src/lib.rs`. A new command must be defined there and added to `generate_handler!`. Svelte camelCase args map to snake_case Rust params (`resumeId` becomes `resume_id`).
- `src-tauri/src/lib.rs` has the thin Tauri command layer plus `run()`. In `setup` it calls `db::open_from_env` and registers the `Store` (`Arc<dyn Repository>`) as managed state. Commands take `State<Store>`.
- `src-tauri/src/db/mod.rs` defines the `Repository` trait, the models, `Backend` parsing and the factory (`open_from_env`, `open_with`). Backends: `sqlite_backend.rs` (rusqlite, default) and `duckdb_backend.rs` (feature-gated). Each backend runs its own migrations from `migrations/sqlite/` or `migrations/duckdb/` (embedded with `include_str!`, idempotent). A new `Repository` method must be implemented in both backends. `conformance::run_all` is the shared behavior test that each backend's tests call. Valid statuses are the `STATUSES` const.
- `src-tauri/src/sources/`: `fetch_job(url)` fetches a public page and parses schema.org `JobPosting` JSON-LD (including `@graph`, and entity-escaped descriptions). It is the first of the planned `JobSource` implementations. LinkedIn pages usually need login, so they often return `NotFound`.
- `src-tauri/src/ai/`: `ChangeSource` trait (async; generic, not `dyn`) with `MessagesSource` (official `anthropic` crate, `Suggestions` output) and `tailor()`, which scores, asks, then vets. `provider.rs` has the `Provider` trait and `create` factory (Anthropic, or compatible servers such as Ollama and LM Studio); compatible servers ignore `output_config.format`, so the schema goes in the prompt. Tests use a fake source and the SDK's `MockHttpClient` (dev-dependency feature `test-util`), so no network or key is needed. API keys live in the OS keyring (`keys.rs`, `keyring` 4.x), one account per provider; only Anthropic falls back to `Client::from_env()`.
- `src-tauri/src/resume/`: `changes.rs` vets and applies suggested edits (honesty warnings for new numbers or job keywords the resume lacks), `export.rs` writes DOCX (zip plus XML) and a hand-written single-font PDF. `import.rs` turns PDF (`pdf-extract`), DOCX (`zip` plus `quick-xml`, reading `word/document.xml`) and md/txt into text. `ats.rs` is the pure local scorer: keyword extraction from the job description (stopwords, skill dictionary weighting, bigrams), match and missing lists, and format checks. The score is 85% keyword coverage plus up to 15 points for format.

## Gotchas

- The Claude model is `claude-opus-5-6` (`Model::ClaudeOpus5_6`). Thinking can't be disabled and effort defaults to `medium` on it. Rust SDK has no tool runner or refusal middleware for non-beta calls.
- `edition` in `src-tauri/Cargo.toml` is `2024`. `2026` is rejected by Cargo 1.100.
- DuckDB reserves some words as identifiers. `at` broke a column, so the history column is `changed_at` in both backends.
- Pin the `duckdb` crate with a tilde (`~1.xxxxx.0`). The crate version encodes the DuckDB engine version.
- Tests use in-memory databases. HTML fixtures live in `src-tauri/tests/fixtures/` and are loaded with `include_str!`.
- Backend errors cross IPC as strings (`Serialize` impls on the error enums), so the UI shows them directly.
