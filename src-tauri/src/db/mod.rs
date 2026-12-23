//! Storage layer. `Repository` is the interface the rest of the app depends on;
//! `open_from_env` is the factory that picks an implementation.
//!
//! Environment variables:
//! - `JOB_TRACKER_DB_BACKEND`: `sqlite` (default) or `duckdb` (needs the `duckdb-backend` cargo feature).
//! - `JOB_TRACKER_DB_PATH`: database file path, or `:memory:`. Defaults to `jobs.sqlite` / `jobs.duckdb`
//!   in the app data directory.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(feature = "duckdb-backend")]
mod duckdb_backend;
mod sqlite_backend;

pub const STATUSES: [&str; 8] = [
    "Saved", "Applied", "Screening", "Interview", "Offer", "Rejected", "Withdrawn", "Ghosted",
];

pub const ENV_BACKEND: &str = "JOB_TRACKER_DB_BACKEND";
pub const ENV_PATH: &str = "JOB_TRACKER_DB_PATH";

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database error: {0}")]
    Backend(String),
    #[error("invalid status: {0}")]
    InvalidStatus(String),
    #[error("{0}")]
    Invalid(String),
    #[error("unknown database backend '{0}' (expected: {1})")]
    UnknownBackend(String, &'static str),
    #[error("lock poisoned")]
    Poisoned,
}

impl Serialize for DbError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Application {
    pub id: i64,
    pub company: String,
    pub position: String,
    pub url: Option<String>,
    pub source: String,
    pub status: String,
    pub salary: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub job_description: Option<String>,
    /// UTC, ISO 8601 (`2026-12-22T16:56:01Z`). Set the first time the status becomes Applied.
    pub applied_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Editable fields of an application. Blank optional fields are stored as empty (NULL).
#[derive(Debug, Clone, Deserialize)]
pub struct UpdateApplication {
    pub company: String,
    pub position: String,
    pub url: Option<String>,
    pub salary: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub job_description: Option<String>,
}

/// One entry in an application's status timeline.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct StatusChange {
    pub status: String,
    pub changed_at: String,
}

/// A follow-up reminder. `due_at` is UTC ISO 8601.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Reminder {
    pub id: i64,
    pub application_id: i64,
    pub company: String,
    pub position: String,
    pub due_at: String,
    pub note: String,
    pub done: bool,
    pub notified: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewApplication {
    pub company: String,
    pub position: String,
    pub url: Option<String>,
    pub source: Option<String>,
    pub salary: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub job_description: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Resume {
    pub id: i64,
    pub name: String,
    pub content_md: String,
    pub file_path: Option<String>,
    pub is_base: bool,
}

/// A tailored resume saved for one application.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ResumeVersion {
    pub id: i64,
    pub application_id: i64,
    pub resume_id: Option<i64>,
    pub content: String,
    pub ats_score: i64,
    pub created_at: String,
}

/// Storage interface. Implementations must be safe to share across threads.
pub trait Repository: Send + Sync {
    fn add(&self, n: NewApplication) -> Result<Application, DbError>;
    fn get(&self, id: i64) -> Result<Application, DbError>;
    fn list(&self) -> Result<Vec<Application>, DbError>;
    /// Validates `status` against `STATUSES`, records history, and sets `applied_at` on the first `Applied`.
    fn set_status(&self, id: i64, status: &str) -> Result<Application, DbError>;
    fn delete(&self, id: i64) -> Result<(), DbError>;
    /// Replace the editable fields and bump `updated_at`. Company and position must not be blank.
    fn update(&self, id: i64, u: UpdateApplication) -> Result<Application, DbError>;
    /// Status timeline, oldest first.
    fn history(&self, id: i64) -> Result<Vec<StatusChange>, DbError>;
    /// Every status change of every application, as `(application_id, change)`, oldest first.
    fn all_history(&self) -> Result<Vec<(i64, StatusChange)>, DbError>;
    #[allow(dead_code)] // used by tests
    fn history_len(&self, id: i64) -> Result<i64, DbError>;

    /// The first resume added becomes the base resume.
    fn add_resume(&self, name: &str, content: &str, file_path: Option<&str>) -> Result<Resume, DbError>;
    fn get_resume(&self, id: i64) -> Result<Resume, DbError>;
    fn list_resumes(&self) -> Result<Vec<Resume>, DbError>;
    fn update_resume(&self, id: i64, name: &str, content: &str) -> Result<Resume, DbError>;
    fn set_base_resume(&self, id: i64) -> Result<(), DbError>;
    fn delete_resume(&self, id: i64) -> Result<(), DbError>;

    /// Write a consistent copy of the whole database to `path`, replacing any file already there.
    fn backup_to(&self, _path: &Path) -> Result<(), DbError> {
        Err(DbError::Invalid("backup is not supported by this database backend".into()))
    }

    fn get_setting(&self, key: &str) -> Result<Option<String>, DbError>;
    fn set_setting(&self, key: &str, value: &str) -> Result<(), DbError>;

    /// `due_at` is a UTC ISO 8601 timestamp. A blank `note` is allowed.
    fn add_reminder(&self, application_id: i64, due_at: &str, note: &str) -> Result<Reminder, DbError>;
    /// Soonest first. With `open_only`, reminders marked done are left out.
    fn list_reminders(&self, open_only: bool) -> Result<Vec<Reminder>, DbError>;
    fn set_reminder_done(&self, id: i64, done: bool) -> Result<(), DbError>;
    fn mark_reminder_notified(&self, id: i64) -> Result<(), DbError>;
    fn delete_reminder(&self, id: i64) -> Result<(), DbError>;

    fn save_version(&self, application_id: i64, resume_id: Option<i64>, content: &str, ats_score: i64) -> Result<ResumeVersion, DbError>;
    fn get_version(&self, id: i64) -> Result<ResumeVersion, DbError>;
    /// Newest first.
    fn list_versions(&self, application_id: i64) -> Result<Vec<ResumeVersion>, DbError>;
}

/// Shared handle stored in Tauri state.
pub type Store = Arc<dyn Repository>;

/// Database timestamps are UTC without a zone (`2026-12-22 16:56:01`, DuckDB adds fractions).
/// The API always returns ISO 8601 with a `Z`, which JavaScript parses unambiguously.
pub(crate) fn to_iso(raw: &str) -> String {
    let raw = raw.trim();
    let raw = raw.split('.').next().unwrap_or(raw);
    let mut s = raw.replacen(' ', "T", 1);
    if !s.is_empty() && !s.ends_with('Z') && !s.contains('+') {
        s.push('Z');
    }
    s
}

/// Parse an ISO 8601 timestamp (with or without an offset or `Z`) and return it as UTC in the database's
/// `YYYY-MM-DD HH:MM:SS` form.
pub(crate) fn to_db_utc(iso: &str) -> Result<String, DbError> {
    let iso = iso.trim();
    let utc = chrono::DateTime::parse_from_rfc3339(iso)
        .map(|d| d.with_timezone(&chrono::Utc).naive_utc())
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(iso.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S"))
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(iso.trim_end_matches('Z'), "%Y-%m-%dT%H:%M"))
        .map_err(|_| DbError::Invalid(format!("'{iso}' is not a valid date and time")))?;
    Ok(utc.format("%Y-%m-%d %H:%M:%S").to_string())
}

/// Trim an optional text field; blank becomes `None`.
pub(crate) fn clean(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Shared validation for `Repository::update`.
pub(crate) fn validate_update(u: &UpdateApplication) -> Result<(), DbError> {
    if u.company.trim().is_empty() || u.position.trim().is_empty() {
        return Err(DbError::Invalid("company and position are required".into()));
    }
    Ok(())
}

pub(crate) fn validate_status(status: &str) -> Result<(), DbError> {
    if STATUSES.contains(&status) {
        Ok(())
    } else {
        Err(DbError::InvalidStatus(status.into()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Sqlite,
    #[cfg(feature = "duckdb-backend")]
    DuckDb,
}

#[cfg(feature = "duckdb-backend")]
const SUPPORTED: &str = "sqlite, duckdb";
#[cfg(not(feature = "duckdb-backend"))]
const SUPPORTED: &str = "sqlite (rebuild with --features duckdb-backend for duckdb)";

impl Backend {
    pub fn parse(s: &str) -> Result<Self, DbError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "sqlite" => Ok(Backend::Sqlite),
            #[cfg(feature = "duckdb-backend")]
            "duckdb" => Ok(Backend::DuckDb),
            other => Err(DbError::UnknownBackend(other.into(), SUPPORTED)),
        }
    }

    fn default_file(self) -> &'static str {
        match self {
            Backend::Sqlite => "jobs.sqlite",
            #[cfg(feature = "duckdb-backend")]
            Backend::DuckDb => "jobs.duckdb",
        }
    }
}

/// Factory: opens the backend selected by the environment (default: SQLite).
pub fn open_from_env(default_dir: &Path) -> Result<Store, DbError> {
    open_with(
        std::env::var(ENV_BACKEND).ok().as_deref(),
        std::env::var(ENV_PATH).ok().as_deref(),
        default_dir,
    )
}

/// Same as `open_from_env` with explicit values, so it can be tested without touching the environment.
pub fn open_with(backend: Option<&str>, path: Option<&str>, default_dir: &Path) -> Result<Store, DbError> {
    let backend = Backend::parse(backend.unwrap_or(""))?;
    let path = path.map(str::trim).filter(|p| !p.is_empty());
    let target = match path {
        Some(":memory:") => None,
        Some(p) => Some(PathBuf::from(p)),
        None => Some(default_dir.join(backend.default_file())),
    };
    if let Some(parent) = target.as_ref().and_then(|t| t.parent()).filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| DbError::Backend(e.to_string()))?;
    }
    let store: Store = match backend {
        Backend::Sqlite => Arc::new(match &target {
            Some(t) => sqlite_backend::SqliteRepo::open(t)?,
            None => sqlite_backend::SqliteRepo::open_in_memory()?,
        }),
        #[cfg(feature = "duckdb-backend")]
        Backend::DuckDb => Arc::new(match &target {
            Some(t) => duckdb_backend::DuckDbRepo::open(t)?,
            None => duckdb_backend::DuckDbRepo::open_in_memory()?,
        }),
    };
    Ok(store)
}

#[cfg(test)]
pub(crate) mod conformance {
    use super::*;

    fn new(company: &str) -> NewApplication {
        NewApplication {
            company: company.into(),
            position: "Rust Engineer".into(),
            url: Some("https://example.com/job/1".into()),
            source: None,
            salary: None,
            location: None,
            notes: None,
            job_description: None,
        }
    }

    /// Behaviour every backend must satisfy.
    pub fn run_all(db: &dyn Repository) {
        let a = db.add(new("Acme")).unwrap();
        assert_eq!((a.status.as_str(), a.source.as_str()), ("Saved", "manual"));
        assert_eq!(db.list().unwrap().len(), 1);

        let a = db.set_status(a.id, "Applied").unwrap();
        assert_eq!(a.status, "Applied");
        assert_eq!(db.history_len(a.id).unwrap(), 2);
        assert!(matches!(db.set_status(a.id, "Bogus"), Err(DbError::InvalidStatus(_))));

        // Timestamps are ISO 8601 UTC, and Applied is stamped once.
        for ts in [&a.created_at, &a.updated_at, a.applied_at.as_ref().unwrap()] {
            assert!(ts.len() == 20 && ts.ends_with('Z') && ts.as_bytes()[10] == b'T', "bad timestamp {ts}");
        }
        let again = db.set_status(a.id, "Interview").unwrap();
        assert_eq!(again.applied_at, a.applied_at, "applied_at is set only the first time");
        let timeline: Vec<String> = db.history(a.id).unwrap().into_iter().map(|c| c.status).collect();
        assert_eq!(timeline, vec!["Saved", "Applied", "Interview"]);
        let a = again;

        let edited = db
            .update(a.id, UpdateApplication {
                company: "  Acme Inc ".into(),
                position: "Staff Engineer".into(),
                url: Some(" https://example.com/new ".into()),
                salary: Some("".into()),
                location: Some("Lisbon".into()),
                notes: None,
                job_description: Some("Do things".into()),
            })
            .unwrap();
        assert_eq!((edited.company.as_str(), edited.position.as_str()), ("Acme Inc", "Staff Engineer"));
        assert_eq!(edited.url.as_deref(), Some("https://example.com/new"));
        assert_eq!((edited.salary, edited.notes), (None, None));
        assert_eq!(edited.status, "Interview", "editing details never changes status");
        assert_eq!(edited.created_at, a.created_at);
        assert!(matches!(
            db.update(a.id, UpdateApplication { company: " ".into(), position: "x".into(), url: None, salary: None, location: None, notes: None, job_description: None }),
            Err(DbError::Invalid(_))
        ));

        db.delete(a.id).unwrap();
        assert!(db.list().unwrap().is_empty());
        assert_eq!(db.history_len(a.id).unwrap(), 0);

        let r1 = db.add_resume("A", "text a", None).unwrap();
        let r2 = db.add_resume("B", "text b", Some("/x.pdf")).unwrap();
        assert!(r1.is_base && !r2.is_base);
        db.set_base_resume(r2.id).unwrap();
        let l = db.list_resumes().unwrap();
        assert_eq!(l[0].id, r2.id);
        assert_eq!(l.iter().filter(|r| r.is_base).count(), 1);
        let u = db.update_resume(r1.id, "A2", "new").unwrap();
        assert_eq!((u.name.as_str(), u.content_md.as_str()), ("A2", "new"));
        db.delete_resume(r1.id).unwrap();
        assert_eq!(db.list_resumes().unwrap().len(), 1);

        // settings
        assert_eq!(db.get_setting("weekly_goal").unwrap(), None);
        db.set_setting("weekly_goal", "5").unwrap();
        db.set_setting("weekly_goal", "7").unwrap();
        assert_eq!(db.get_setting("weekly_goal").unwrap().as_deref(), Some("7"));

        let app = db.add(new("Globex")).unwrap();

        // reminders
        let late = db.add_reminder(app.id, "2026-12-30T09:00:00Z", "follow up").unwrap();
        let soon = db.add_reminder(app.id, "2026-12-24T12:30:00-03:00", "").unwrap();
        assert_eq!(soon.due_at, "2026-12-24T15:30:00Z", "offsets are converted to UTC");
        assert_eq!((soon.company.as_str(), soon.position.as_str()), ("Globex", "Rust Engineer"));
        assert!(!soon.done && !soon.notified);
        let ids: Vec<i64> = db.list_reminders(true).unwrap().into_iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![soon.id, late.id], "soonest first");
        db.set_reminder_done(soon.id, true).unwrap();
        db.mark_reminder_notified(late.id).unwrap();
        assert_eq!(db.list_reminders(true).unwrap().len(), 1);
        let all = db.list_reminders(false).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().find(|r| r.id == late.id).unwrap().notified);
        assert!(matches!(db.add_reminder(app.id, "next tuesday", ""), Err(DbError::Invalid(_))));
        db.delete_reminder(late.id).unwrap();
        assert_eq!(db.list_reminders(false).unwrap().len(), 1);
        db.add_reminder(app.id, "2026-12-31T00:00:00Z", "gone with the app").unwrap();

        let v1 = db.save_version(app.id, Some(r2.id), "first", 40).unwrap();
        let v2 = db.save_version(app.id, None, "second", 75).unwrap();
        assert_eq!((v1.application_id, v1.ats_score, v1.resume_id), (app.id, 40, Some(r2.id)));
        assert_eq!(v2.resume_id, None);
        assert!(!v1.created_at.is_empty());
        let list = db.list_versions(app.id).unwrap();
        assert_eq!(list.iter().map(|v| v.id).collect::<Vec<_>>(), vec![v2.id, v1.id]);
        assert_eq!(db.get_version(v1.id).unwrap().content, "first");
        assert!(db.list_versions(app.id + 999).unwrap().is_empty());
        db.delete(app.id).unwrap();
        assert!(db.list_versions(app.id).unwrap().is_empty(), "deleting an application removes its versions");
        assert!(db.list_reminders(false).unwrap().is_empty(), "deleting an application removes its reminders");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_utc_accepts_common_iso_forms() {
        assert_eq!(to_db_utc("2026-12-24T15:30:00Z").unwrap(), "2026-12-24 15:30:00");
        assert_eq!(to_db_utc("2026-12-24T12:30:00-03:00").unwrap(), "2026-12-24 15:30:00");
        assert_eq!(to_db_utc("2026-12-24T15:30").unwrap(), "2026-12-24 15:30:00");
        assert!(to_db_utc("tomorrow").is_err());
    }

    #[test]
    fn timestamps_become_iso_utc() {
        assert_eq!(to_iso("2026-12-22 16:56:01"), "2026-12-22T16:56:01Z");
        assert_eq!(to_iso("2026-12-22 16:56:01.123456"), "2026-12-22T16:56:01Z");
        assert_eq!(to_iso("2026-12-22T16:56:01Z"), "2026-12-22T16:56:01Z");
        assert_eq!(to_iso(""), "");
    }

    #[test]
    fn defaults_to_sqlite() {
        assert_eq!(Backend::parse("").unwrap(), Backend::Sqlite);
        assert_eq!(Backend::parse(" SQLite ").unwrap(), Backend::Sqlite);
    }

    #[test]
    fn unknown_backend_is_an_error() {
        assert!(matches!(Backend::parse("oracle"), Err(DbError::UnknownBackend(..))));
    }

    #[test]
    fn factory_opens_in_memory_sqlite() {
        let db = open_with(None, Some(":memory:"), Path::new("/nonexistent")).unwrap();
        conformance::run_all(db.as_ref());
    }

    #[test]
    fn factory_uses_default_file_in_dir_and_persists() {
        let dir = std::env::temp_dir().join(format!("job-tracker-test-{}", std::process::id()));
        {
            let db = open_with(None, None, &dir).unwrap();
            db.add_resume("persisted", "x", None).unwrap();
        }
        assert!(dir.join("jobs.sqlite").exists());
        let db = open_with(Some("sqlite"), None, &dir).unwrap();
        assert_eq!(db.list_resumes().unwrap()[0].name, "persisted");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(feature = "duckdb-backend")]
    #[test]
    fn factory_opens_in_memory_duckdb() {
        let db = open_with(Some("duckdb"), Some(":memory:"), Path::new("/nonexistent")).unwrap();
        conformance::run_all(db.as_ref());
    }
}
