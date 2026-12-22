use duckdb::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

pub const STATUSES: [&str; 8] = [
    "Saved", "Applied", "Screening", "Interview", "Offer", "Rejected", "Withdrawn", "Ghosted",
];

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error(transparent)]
    Duck(#[from] duckdb::Error),
    #[error("invalid status: {0}")]
    InvalidStatus(String),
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
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Resume {
    pub id: i64,
    pub name: String,
    pub content_md: String,
    pub file_path: Option<String>,
    pub is_base: bool,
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

pub struct Db(Mutex<Connection>);

impl Db {
    pub fn open(path: &Path) -> Result<Self, DbError> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self, DbError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, DbError> {
        conn.execute_batch(include_str!("../../migrations/001_init.sql"))?;
        conn.execute_batch(include_str!("../../migrations/002_resumes.sql"))?;
        Ok(Db(Mutex::new(conn)))
    }

    fn conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, DbError> {
        self.0.lock().map_err(|_| DbError::Poisoned)
    }

    pub fn add(&self, n: NewApplication) -> Result<Application, DbError> {
        let conn = self.conn()?;
        let id: i64 = conn.query_row(
            "INSERT INTO applications (company, position, url, source, salary, location, notes, job_description)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
            params![
                n.company, n.position, n.url,
                n.source.unwrap_or_else(|| "manual".into()),
                n.salary, n.location, n.notes, n.job_description
            ],
            |r| r.get(0),
        )?;
        conn.execute(
            "INSERT INTO status_history (application_id, status) VALUES (?, 'Saved')",
            params![id],
        )?;
        drop(conn);
        self.get(id)
    }

    pub fn get(&self, id: i64) -> Result<Application, DbError> {
        let conn = self.conn()?;
        Ok(conn.query_row(
            "SELECT id, company, position, url, source, status, salary, location, notes, job_description
             FROM applications WHERE id = ?",
            params![id],
            row_to_app,
        )?)
    }

    pub fn list(&self) -> Result<Vec<Application>, DbError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, company, position, url, source, status, salary, location, notes, job_description
             FROM applications ORDER BY updated_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], row_to_app)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn set_status(&self, id: i64, status: &str) -> Result<Application, DbError> {
        if !STATUSES.contains(&status) {
            return Err(DbError::InvalidStatus(status.into()));
        }
        let conn = self.conn()?;
        conn.execute(
            "UPDATE applications SET status = ?, updated_at = current_timestamp,
             applied_at = CASE WHEN ? = 'Applied' AND applied_at IS NULL THEN current_timestamp ELSE applied_at END
             WHERE id = ?",
            params![status, status, id],
        )?;
        conn.execute(
            "INSERT INTO status_history (application_id, status) VALUES (?, ?)",
            params![id, status],
        )?;
        drop(conn);
        self.get(id)
    }

    pub fn delete(&self, id: i64) -> Result<(), DbError> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM status_history WHERE application_id = ?", params![id])?;
        conn.execute("DELETE FROM applications WHERE id = ?", params![id])?;
        Ok(())
    }

    pub fn add_resume(&self, name: &str, content: &str, file_path: Option<&str>) -> Result<Resume, DbError> {
        let conn = self.conn()?;
        let first: i64 = conn.query_row("SELECT count(*) FROM resumes", [], |r| r.get(0))?;
        let id: i64 = conn.query_row(
            "INSERT INTO resumes (name, content_md, file_path, is_base) VALUES (?, ?, ?, ?) RETURNING id",
            params![name, content, file_path, first == 0],
            |r| r.get(0),
        )?;
        drop(conn);
        self.get_resume(id)
    }

    pub fn get_resume(&self, id: i64) -> Result<Resume, DbError> {
        let conn = self.conn()?;
        Ok(conn.query_row(
            "SELECT id, name, content_md, file_path, is_base FROM resumes WHERE id = ?",
            params![id],
            row_to_resume,
        )?)
    }

    pub fn list_resumes(&self) -> Result<Vec<Resume>, DbError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, content_md, file_path, is_base FROM resumes ORDER BY is_base DESC, id",
        )?;
        let rows = stmt.query_map([], row_to_resume)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn update_resume(&self, id: i64, name: &str, content: &str) -> Result<Resume, DbError> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE resumes SET name = ?, content_md = ?, updated_at = current_timestamp WHERE id = ?",
            params![name, content, id],
        )?;
        drop(conn);
        self.get_resume(id)
    }

    pub fn set_base_resume(&self, id: i64) -> Result<(), DbError> {
        let conn = self.conn()?;
        conn.execute("UPDATE resumes SET is_base = (id = ?)", params![id])?;
        Ok(())
    }

    pub fn delete_resume(&self, id: i64) -> Result<(), DbError> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM resumes WHERE id = ?", params![id])?;
        Ok(())
    }

    pub fn history_len(&self, id: i64) -> Result<i64, DbError> {
        let conn = self.conn()?;
        Ok(conn.query_row(
            "SELECT count(*) FROM status_history WHERE application_id = ?",
            params![id],
            |r| r.get(0),
        )?)
    }
}

fn row_to_resume(r: &duckdb::Row) -> duckdb::Result<Resume> {
    Ok(Resume { id: r.get(0)?, name: r.get(1)?, content_md: r.get(2)?, file_path: r.get(3)?, is_base: r.get(4)? })
}

fn row_to_app(r: &duckdb::Row) -> duckdb::Result<Application> {
    Ok(Application {
        id: r.get(0)?,
        company: r.get(1)?,
        position: r.get(2)?,
        url: r.get(3)?,
        source: r.get(4)?,
        status: r.get(5)?,
        salary: r.get(6)?,
        location: r.get(7)?,
        notes: r.get(8)?,
        job_description: r.get(9)?,
    })
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn add_and_list() {
        let db = Db::open_in_memory().unwrap();
        let a = db.add(new("Acme")).unwrap();
        assert_eq!(a.status, "Saved");
        assert_eq!(a.source, "manual");
        assert_eq!(db.list().unwrap().len(), 1);
    }

    #[test]
    fn status_change_records_history() {
        let db = Db::open_in_memory().unwrap();
        let a = db.add(new("Acme")).unwrap();
        let a = db.set_status(a.id, "Applied").unwrap();
        assert_eq!(a.status, "Applied");
        assert_eq!(db.history_len(a.id).unwrap(), 2);
    }

    #[test]
    fn rejects_invalid_status() {
        let db = Db::open_in_memory().unwrap();
        let a = db.add(new("Acme")).unwrap();
        assert!(matches!(db.set_status(a.id, "Bogus"), Err(DbError::InvalidStatus(_))));
    }

    #[test]
    fn first_resume_is_base_and_base_can_move() {
        let db = Db::open_in_memory().unwrap();
        let a = db.add_resume("A", "text a", None).unwrap();
        let b = db.add_resume("B", "text b", Some("/x.pdf")).unwrap();
        assert!(a.is_base && !b.is_base);
        db.set_base_resume(b.id).unwrap();
        let l = db.list_resumes().unwrap();
        assert_eq!(l[0].id, b.id);
        assert!(l.iter().filter(|r| r.is_base).count() == 1);
        let u = db.update_resume(a.id, "A2", "new").unwrap();
        assert_eq!((u.name.as_str(), u.content_md.as_str()), ("A2", "new"));
        db.delete_resume(a.id).unwrap();
        assert_eq!(db.list_resumes().unwrap().len(), 1);
    }

    #[test]
    fn delete_removes_rows() {
        let db = Db::open_in_memory().unwrap();
        let a = db.add(new("Acme")).unwrap();
        db.delete(a.id).unwrap();
        assert!(db.list().unwrap().is_empty());
        assert_eq!(db.history_len(a.id).unwrap(), 0);
    }
}
