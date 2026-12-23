ALTER TABLE applications ADD COLUMN IF NOT EXISTS created_at TIMESTAMP;
UPDATE applications SET created_at = updated_at WHERE created_at IS NULL;
