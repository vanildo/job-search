CREATE SEQUENCE IF NOT EXISTS seq_applications START 1;
CREATE SEQUENCE IF NOT EXISTS seq_history START 1;

CREATE TABLE IF NOT EXISTS applications (
    id              BIGINT PRIMARY KEY DEFAULT nextval('seq_applications'),
    company         VARCHAR NOT NULL,
    position        VARCHAR NOT NULL,
    url             VARCHAR,
    source          VARCHAR NOT NULL DEFAULT 'manual',
    status          VARCHAR NOT NULL DEFAULT 'Saved',
    applied_at      TIMESTAMP,
    salary          VARCHAR,
    location        VARCHAR,
    notes           VARCHAR,
    job_description VARCHAR,
    updated_at      TIMESTAMP NOT NULL DEFAULT current_timestamp
);

CREATE TABLE IF NOT EXISTS status_history (
    id             BIGINT PRIMARY KEY DEFAULT nextval('seq_history'),
    application_id BIGINT NOT NULL,
    status         VARCHAR NOT NULL,
    changed_at     TIMESTAMP NOT NULL DEFAULT current_timestamp
);
