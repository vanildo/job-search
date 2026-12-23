# Job Tracker

A personal, local-first desktop app for tracking job applications. It records each application's status, position and link, tailors resumes to a job, and scores them for ATS (applicant tracking system) fit.

**Stack:** Tauri 2 (Rust) · SvelteKit + Svelte 5 · SQLite (bundled; DuckDB optional) · Claude API (`claude-opus-5-6` via the official `anthropic` crate) or any Anthropic-compatible server such as Ollama or LM Studio

## Status

| Phase | Scope | State |
|---|---|---|
| 1 | Scaffold, database migrations, application CRUD, kanban board, import from a job link | Built. Rust tests pass; the GUI has not been run by hand |
| 2 | Resume import (PDF, DOCX, MD, TXT), local ATS scoring, base-resume management | Built. Rust tests pass; the GUI has not been run by hand |
| 3 | Claude rewriting with diff review, resume versions per application, DOCX/PDF export | Built. Rust tests pass (Claude calls are mocked); not yet run against the live API or in the GUI |
| 4 | Opt-in LinkedIn MCP client, dashboard, reminders | Implemented, not yet run in the GUI |
| 5 | The app's own MCP server, Gmail status sync | Planned |

## Development

```bash
npm install
npm run tauri dev        # run the app
npm run check            # svelte-check + TypeScript
cd src-tauri && cargo test
cargo test parses_fixture   # a single test, matched by name
```

The default build uses bundled SQLite and compiles in about 30 seconds.

### Database configuration

Storage sits behind a `Repository` trait, and a factory picks the implementation at startup.

| Variable | Values | Default |
|---|---|---|
| `JOB_TRACKER_DB_BACKEND` | `sqlite`, `duckdb` | `sqlite` |
| `JOB_TRACKER_DB_PATH` | a file path, or `:memory:` | `jobs.sqlite` or `jobs.duckdb` in the app data directory |

DuckDB is opt-in at build time: `cargo build --features duckdb-backend`. It compiles DuckDB's C++ from source (10+ minutes, and again whenever the dependency set changes). Without the feature, asking for `duckdb` returns an error at startup. The DuckDB backend is written but has not been compiled or tested yet.

## Planned features

**Tracking**
- A settings menu in the header, with sections on the left: Appearance (light, dark or follow the OS, remembered between runs) AI (provider, model and API key), LinkedIn (MCP server) and Data (CSV export and backup).
- Kanban board with 8 statuses: Saved, Applied, Screening, Interview, Offer, Rejected, Withdrawn, Ghosted.
- Status history for every change, shown as a timeline in the opportunity window.
- Click a card to open a window with every detail: view, edit (company, position, link, location, salary, description, notes), change status, open the link, or delete. Cards show when they were last updated ("3 days ago", full date on hover) and when you applied.
- Import from a job link by reading the page's schema.org `JobPosting` data, falling back to the page title and description. If the import fails, the form opens its manual fields (location, salary, pasted job description, notes) with the link kept, so the opportunity can still be added.
- Duplicate detection by URL and by company plus title.
- Follow-up reminders as desktop notifications.
- Quick add from the clipboard URL through a tray icon or global hotkey.

**Resume and ATS**
- Import a resume from PDF, DOCX, Markdown or text. One resume is the base.
- Local scoring against a job description: weighted keywords, matched and missing lists, and format checks (section headings, tables, email, length).
- AI rewriting with Claude or any Anthropic-compatible provider (Ollama, LM Studio, a gateway). API keys are kept in the OS keyring.
  - The prompt must not invent experience. It may only reorder, reword and surface skills the resume already shows.
  - Every change is shown as a diff and accepted one by one. The score is recomputed after each acceptance.
- A saved resume version per application, with ATS-safe DOCX and PDF export. The tailored preview can also be exported without saving a version.
- Optional cover-letter draft and interview-prep questions.

**Integrations**
- LinkedIn through an optional, user-configured MCP server (off by default).
- The app's own MCP server, so Claude can manage the tracker from chat.
- Gmail import to update status from recruiter and rejection emails.

**Insights and data**
- Dashboard: funnel conversion, response rate by source, time in each stage, weekly application goal.
- CSV export and a backup of the database file.

### LinkedIn caveat

LinkedIn has no public API for jobs or applications. Community MCP servers exist, such as `stickerdaniel/linkedin-mcp-server`, but they scrape LinkedIn using a session cookie. That conflicts with LinkedIn's terms of service, can restrict your account, and breaks when LinkedIn changes its pages. For that reason the LinkedIn MCP adapter is opt-in and the app works fully without it. The paste-a-link import covers any site that publishes JSON-LD.

## Target architecture

```mermaid
flowchart LR
    subgraph UI["SvelteKit UI (webview)"]
        Board[Kanban board]
        ResumeUI[Resume editor and diff view]
        Dash[Dashboard]
    end

    subgraph Core["Tauri core (Rust)"]
        Cmd[Tauri commands]
        DB[(db module<br/>Repository trait + factory)]
        Src[sources module<br/>JobSource trait]
        Res[resume module<br/>import, ATS scorer, export]
        AI[ai module<br/>Claude client]
        McpC[MCP client]
        McpS[MCP server]
        Rem[Reminders and notifications]
    end

    Duck[(SQLite file jobs.sqlite<br/>or DuckDB, by env var)]
    Keyring[(OS keyring<br/>API key)]
    Web[Public job pages<br/>JSON-LD]
    Claude[Claude API]
    LiMcp[LinkedIn MCP server<br/>opt-in]
    Gmail[Gmail MCP]
    Chat[Claude chat or other MCP clients]

    Board & ResumeUI & Dash -->|invoke| Cmd
    Cmd --> DB --> Duck
    Cmd --> Src
    Cmd --> Res
    Cmd --> AI
    Src -->|HTTP| Web
    Src --> McpC
    McpC -->|stdio| LiMcp
    McpC -->|status sync| Gmail
    AI -->|HTTPS| Claude
    AI --> Keyring
    Res --> DB
    Rem --> DB
    Chat -->|stdio| McpS --> DB
```

Today only the `db`, `sources` (JSON-LD fetch) and `resume` (import and local scoring) modules exist. The `ai`, MCP client and server, reminders and export parts are planned.

## Data model

Tables marked *(planned)* do not exist yet.

```mermaid
erDiagram
    applications ||--o{ status_history : records
    applications ||--o{ resume_versions : "has (planned)"
    resumes ||--o{ resume_versions : "source of (planned)"
    applications ||--o{ reminders : "has (planned)"
    applications ||--o{ contacts : "has (planned)"

    applications {
        bigint id PK
        varchar company
        varchar position
        varchar url
        varchar source
        varchar status
        timestamp applied_at
        timestamp created_at
        varchar salary
        varchar location
        varchar notes
        varchar job_description
        timestamp updated_at
    }
    status_history {
        bigint id PK
        bigint application_id FK
        varchar status
        timestamp changed_at
    }
    resumes {
        bigint id PK
        varchar name
        varchar content_md
        varchar file_path
        boolean is_base
        timestamp updated_at
    }
    resume_versions {
        bigint id PK
        bigint application_id FK
        bigint resume_id FK
        varchar content
        int ats_score
        timestamp created_at
    }
    reminders {
        bigint id PK
        bigint application_id FK
        timestamp due_at
        varchar note
    }
    contacts {
        bigint id PK
        bigint application_id FK
        varchar name
        varchar email
        varchar role
    }
```

## Main sequences

### Import a job from a link (built)

```mermaid
sequenceDiagram
    actor U as User
    participant UI as Svelte UI
    participant C as import_job command
    participant S as sources::fetch_job
    participant W as Job page
    participant D as Db

    U->>UI: Paste link, click "Import from link"
    UI->>C: invoke import_job(url)
    C->>S: fetch_job(url)
    S->>S: reject non-http(s) URLs
    S->>W: GET (15 s timeout)
    W-->>S: HTML
    S->>S: parse JSON-LD JobPosting, strip HTML from description
    alt no JobPosting found
        S-->>UI: error "no JobPosting data found"
        UI-->>U: Show message, user fills the form by hand
    else found
        S-->>UI: JobData
        UI-->>U: Prefill company, position, location, salary, description
        U->>UI: Review, click Add
        UI->>D: add_application (status Saved, history row)
        D-->>UI: Application
    end
```

### Change status by drag and drop (built)

```mermaid
sequenceDiagram
    actor U as User
    participant UI as Svelte UI
    participant D as Db
    U->>UI: Drop card on a column
    UI->>D: set_status(id, status)
    D->>D: validate against STATUSES
    D->>D: update row, set applied_at on first Applied
    D->>D: insert status_history row
    D-->>UI: updated Application
    UI->>D: list_applications
    D-->>UI: all applications, board redraws
```

### Import a resume and score it against a job (Phase 2)

```mermaid
sequenceDiagram
    actor U as User
    participant UI as Svelte UI
    participant C as Tauri commands
    participant I as resume::import
    participant A as resume::ats
    participant D as Db

    U->>UI: Enter resume path, click Import
    UI->>C: import_resume(path)
    C->>I: import_file(path)
    I-->>C: plain text (PDF, DOCX, MD or TXT)
    C->>D: add_resume (first one becomes base)
    D-->>UI: Resume

    U->>UI: Pick resume and application, click Score
    UI->>C: score_resume(resume_id, application_id)
    C->>D: get_resume, get application
    alt application has no job description
        C-->>UI: error
    else has description
        C->>A: score(resume, job_description)
        A->>A: extract weighted keywords
        A->>A: match, list missing, check format
        A-->>UI: score, matched, missing, format issues
    end
```

### Tailor a resume with Claude (Phase 3)

```mermaid
sequenceDiagram
    actor U as User
    participant UI as Svelte UI
    participant C as Tauri commands
    participant A as resume::ats
    participant AI as ai (Claude client)
    participant K as OS keyring
    participant Cl as Claude API
    participant D as Db

    U->>UI: Choose application and base resume, click Tailor
    UI->>C: tailor_resume(application_id, resume_id)
    C->>A: score(resume, job_description)
    A-->>C: baseline score and missing keywords
    C->>K: read API key
    C->>AI: rewrite(resume, job_description, missing)
    AI->>Cl: prompt (no invented experience, keep facts)
    Cl-->>AI: suggested changes
    AI-->>UI: list of diffs
    loop each change
        U->>UI: Accept or reject
        UI->>C: rescore(current text)
        C->>A: score(...)
        A-->>UI: new score
    end
    U->>UI: Save and export
    UI->>C: save_version(application_id, text)
    C->>D: insert resume_versions row with ats_score
    C-->>U: ATS-safe DOCX and PDF
```

### LinkedIn import through MCP (Phase 4, opt-in)

```mermaid
sequenceDiagram
    actor U as User
    participant UI as Svelte UI
    participant S as sources (JobSource)
    participant M as MCP client
    participant L as LinkedIn MCP server
    participant D as Db

    U->>UI: Enable LinkedIn source in settings (explicit opt-in)
    U->>UI: Paste LinkedIn job link
    UI->>S: import(url)
    S->>S: try public JSON-LD fetch first
    alt public fetch fails and MCP enabled
        S->>M: get_job_details(job_id)
        M->>L: stdio call
        L-->>M: title, company, description, apply link
        M-->>S: JobData
    end
    S-->>UI: JobData or error
    U->>UI: Review and add
    UI->>D: add_application (source "linkedin")
```

### Claude manages the tracker over MCP (Phase 5)

```mermaid
sequenceDiagram
    actor U as User
    participant Ch as Claude chat
    participant Ms as App MCP server
    participant D as Db

    U->>Ch: "Mark the Acme application as Interview"
    Ch->>Ms: list_applications, set_status
    Ms->>D: query and update
    D-->>Ms: updated Application
    Ms-->>Ch: result
    Ch-->>U: Confirmation
```

## Implementation plan

Each phase ends with passing tests and a manual check in `npm run tauri dev`.

### Phase 1: tracker core (built)
- Tauri and SvelteKit scaffold, `rusqlite` with `bundled`.
- Migrations for `applications` and `status_history`, per backend.
- `Repository` trait with SQLite (default) and DuckDB (feature-gated) implementations. Status history on every change.
- Commands: `list_applications`, `add_application`, `set_status`, `delete_application`, `import_job`.
- JSON-LD `JobPosting` parser with fixture tests.
- Kanban UI with drag and drop and an import button.
- **Still to do:** run the GUI end to end, add edit-in-place for notes and fields, and duplicate detection.

### Phase 2: resumes and local ATS scoring (built)
- `resumes` table and `Repository` resume methods (first resume becomes base, base can move).
- `resume::import`: PDF, DOCX, MD, TXT to text.
- `resume::ats`: keyword extraction, matching, missing list, format checks.
- Commands: `list_resumes`, `import_resume`, `save_resume`, `set_base_resume`, `delete_resume`, `score_resume`.
- **Still to do:** replace the path text box with a file picker (Tauri dialog plugin), add a resume editor, and tune scoring on real job descriptions.

### Phase 3: Claude rewriting (built)
- `ai` module: official `anthropic` crate, structured output (`parse::<Suggestions>`), model `claude-opus-5-6`. Credentials: a key saved in the OS keyring, else `ANTHROPIC_API_KEY` or an `ant auth login` profile.
- Providers (`ai::provider`): a `Provider` trait and a `create` factory covering Anthropic, Ollama, LM Studio and any other Anthropic-compatible base URL. The choice is saved in `ai_provider.json` in the app data dir. Compatible servers get their own keyring entry per base URL and never receive Anthropic credentials. They ignore structured output, so the JSON schema is sent in the prompt and the reply is parsed leniently; small local models may return weak or unusable suggestions.
- Prompt forbids invented experience. Claude returns small edits (`original`, `replacement`, `reason`) plus `unsupported_keywords`.
- `resume::changes::vet` drops edits whose original text isn't in the resume exactly once, and warns when an edit adds a number or a job keyword the resume never mentions. Edits with warnings start unticked.
- Diff view with per-edit accept and live rescoring (`preview_changes` applies the accepted edits and scores the result; nothing is saved).
- `resume_versions` table (both backends). `save_version` stores the text with its ATS score.
- Export (`resume::export`): DOCX and PDF built in-process as a single column of plain text, plus Markdown. Both round-trip through the app's own importers in tests.
- Commands: `suggest_changes`, `preview_changes`, `save_version`, `list_versions`, `export_version`, `export_resume`, `get_ai_provider`, `save_ai_provider`, `save_api_key`, `clear_api_key`, `api_key_status`.
- **Still to do:** run against the live API, cover letter and interview prep, refusal fallbacks (the SDK's fallback middleware only covers the beta endpoint, which the structured-output call doesn't use), and PDF output for non-Latin-1 characters (they print as `?`).

### Phase 4: LinkedIn (opt-in), dashboard, reminders (implemented)
- `JobSource` trait (`sources/mod.rs`) with the public-page source and the MCP source. `sources::import` reads the page first and asks the MCP server only for LinkedIn links when the page failed or had no description; fields the server lacks are filled from the page.
- MCP client (`sources/mcp.rs`, `rmcp` over stdio). Off by default. Command, arguments, tool name (`get_job_details`) and id argument (`job_id`) are all settings, because community servers differ. Environment variables (often a session cookie) live in the OS keyring, never in the database, and the UI only ever sees `KEY=********`. A "test connection" action lists the server's tools. Tests run against a fake MCP server (`tests/fixtures/fake_mcp_server.py`, needs `python3`; the tests skip when it is missing).
- Dashboard (`stats/`): pure functions over applications and status history, so they work on any backend. Funnel (a skipped stage still counts as reached), response rate overall and by source, average days per stage, applications per week against a weekly goal.
- Reminders: `reminders` and `settings` tables, a list on the board, a section in the opportunity modal, and a 30-second background loop (`reminders.rs`) that shows desktop notifications through `tauri-plugin-notification` and marks them notified only after they were shown.
- Export: CSV (cells starting with `=`, `+`, `-` or `@` get a leading apostrophe) and a database backup (`VACUUM INTO`, SQLite only). Parquet was dropped: it needs DuckDB.
- **Still to do:** run the GUI end to end, try a real LinkedIn MCP server, compile the DuckDB backend with the new methods (`backup_to` is not implemented there), and a file picker for the export paths.

### Phase 5: own MCP server and email sync
- Expose tracker tools over MCP (list, add, set status, score).
- Gmail sync that proposes status updates from recruiter and rejection emails. The user confirms each one.

## Design notes

- **SQLite is the default** because it builds in seconds. Both backends keep one connection behind a `Mutex` with short transactions, which is fine at this scale. DuckDB suits the planned dashboard queries and is kept as an option.
- Check DuckDB reserved words before naming columns (`at` is reserved, so the history column is `changed_at`). Pin the `duckdb` crate with a tilde, because its version encodes the DuckDB engine version.
- **Privacy:** data stays on disk. Resume text is sent only when you run an AI rewrite, to the provider you chose (with a local server it stays on your machine).
