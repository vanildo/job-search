CREATE SEQUENCE IF NOT EXISTS seq_reminders START 1;

CREATE TABLE IF NOT EXISTS settings (
    key   VARCHAR PRIMARY KEY,
    value VARCHAR NOT NULL
);

CREATE TABLE IF NOT EXISTS reminders (
    id             BIGINT PRIMARY KEY DEFAULT nextval('seq_reminders'),
    application_id BIGINT NOT NULL,
    due_at         TIMESTAMP NOT NULL,
    note           VARCHAR NOT NULL DEFAULT '',
    done           BOOLEAN NOT NULL DEFAULT false,
    notified       BOOLEAN NOT NULL DEFAULT false,
    created_at     TIMESTAMP NOT NULL DEFAULT current_timestamp
);
