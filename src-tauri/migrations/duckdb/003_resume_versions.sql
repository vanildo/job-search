CREATE SEQUENCE IF NOT EXISTS seq_resume_versions START 1;

CREATE TABLE IF NOT EXISTS resume_versions (
    id             BIGINT PRIMARY KEY DEFAULT nextval('seq_resume_versions'),
    application_id BIGINT NOT NULL,
    resume_id      BIGINT,
    content        VARCHAR NOT NULL,
    ats_score      INTEGER NOT NULL,
    created_at     TIMESTAMP NOT NULL DEFAULT current_timestamp
);
