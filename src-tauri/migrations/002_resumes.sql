CREATE SEQUENCE IF NOT EXISTS seq_resumes START 1;

CREATE TABLE IF NOT EXISTS resumes (
    id          BIGINT PRIMARY KEY DEFAULT nextval('seq_resumes'),
    name        VARCHAR NOT NULL,
    content_md  VARCHAR NOT NULL,
    file_path   VARCHAR,
    is_base     BOOLEAN NOT NULL DEFAULT false,
    updated_at  TIMESTAMP NOT NULL DEFAULT current_timestamp
);
