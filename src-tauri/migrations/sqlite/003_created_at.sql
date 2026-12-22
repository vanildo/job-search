-- Applied by SqliteRepo::init only when the column is missing (SQLite has no ADD COLUMN IF NOT EXISTS).
ALTER TABLE applications ADD COLUMN created_at TEXT;
UPDATE applications SET created_at = updated_at WHERE created_at IS NULL;
