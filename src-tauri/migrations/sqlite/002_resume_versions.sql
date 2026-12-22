CREATE TABLE IF NOT EXISTS resume_versions (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    application_id INTEGER NOT NULL,
    resume_id      INTEGER,
    content        TEXT NOT NULL,
    ats_score      INTEGER NOT NULL,
    created_at     TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
