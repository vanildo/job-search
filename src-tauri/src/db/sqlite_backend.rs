use super::{validate_status, Application, DbError, NewApplication, Repository, Resume, ResumeVersion};
use rusqlite::{params, Connection};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        DbError::Backend(e.to_string())
    }
}

pub struct SqliteRepo(Mutex<Connection>);

const APP_COLS: &str = "id, company, position, url, source, status, salary, location, notes, job_description";
const VERSION_COLS: &str = "id, application_id, resume_id, content, ats_score, created_at";
const RESUME_COLS: &str = "id, name, content_md, file_path, is_base";

impl SqliteRepo {
    pub fn open(path: &Path) -> Result<Self, DbError> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self, DbError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, DbError> {
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(include_str!("../../migrations/sqlite/001_init.sql"))?;
        conn.execute_batch(include_str!("../../migrations/sqlite/002_resume_versions.sql"))?;
        Ok(SqliteRepo(Mutex::new(conn)))
    }

    fn conn(&self) -> Result<MutexGuard<'_, Connection>, DbError> {
        self.0.lock().map_err(|_| DbError::Poisoned)
    }
}

fn row_to_app(r: &rusqlite::Row) -> rusqlite::Result<Application> {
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

fn row_to_version(r: &rusqlite::Row) -> rusqlite::Result<ResumeVersion> {
    Ok(ResumeVersion {
        id: r.get(0)?,
        application_id: r.get(1)?,
        resume_id: r.get(2)?,
        content: r.get(3)?,
        ats_score: r.get(4)?,
        created_at: r.get(5)?,
    })
}

fn row_to_resume(r: &rusqlite::Row) -> rusqlite::Result<Resume> {
    Ok(Resume { id: r.get(0)?, name: r.get(1)?, content_md: r.get(2)?, file_path: r.get(3)?, is_base: r.get(4)? })
}

impl Repository for SqliteRepo {
    fn add(&self, n: NewApplication) -> Result<Application, DbError> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let id: i64 = tx.query_row(
            "INSERT INTO applications (company, position, url, source, salary, location, notes, job_description)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
            params![
                n.company, n.position, n.url,
                n.source.unwrap_or_else(|| "manual".into()),
                n.salary, n.location, n.notes, n.job_description
            ],
            |r| r.get(0),
        )?;
        tx.execute("INSERT INTO status_history (application_id, status) VALUES (?, 'Saved')", params![id])?;
        tx.commit()?;
        drop(conn);
        self.get(id)
    }

    fn get(&self, id: i64) -> Result<Application, DbError> {
        let conn = self.conn()?;
        Ok(conn.query_row(
            &format!("SELECT {APP_COLS} FROM applications WHERE id = ?"),
            params![id],
            row_to_app,
        )?)
    }

    fn list(&self) -> Result<Vec<Application>, DbError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {APP_COLS} FROM applications ORDER BY updated_at DESC, id DESC"
        ))?;
        let rows = stmt.query_map([], row_to_app)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    fn set_status(&self, id: i64, status: &str) -> Result<Application, DbError> {
        validate_status(status)?;
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE applications SET status = ?1, updated_at = CURRENT_TIMESTAMP,
             applied_at = CASE WHEN ?1 = 'Applied' AND applied_at IS NULL THEN CURRENT_TIMESTAMP ELSE applied_at END
             WHERE id = ?2",
            params![status, id],
        )?;
        tx.execute("INSERT INTO status_history (application_id, status) VALUES (?, ?)", params![id, status])?;
        tx.commit()?;
        drop(conn);
        self.get(id)
    }

    fn delete(&self, id: i64) -> Result<(), DbError> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM status_history WHERE application_id = ?", params![id])?;
        tx.execute("DELETE FROM resume_versions WHERE application_id = ?", params![id])?;
        tx.execute("DELETE FROM applications WHERE id = ?", params![id])?;
        tx.commit()?;
        Ok(())
    }

    fn history_len(&self, id: i64) -> Result<i64, DbError> {
        let conn = self.conn()?;
        Ok(conn.query_row("SELECT count(*) FROM status_history WHERE application_id = ?", params![id], |r| r.get(0))?)
    }

    fn add_resume(&self, name: &str, content: &str, file_path: Option<&str>) -> Result<Resume, DbError> {
        let conn = self.conn()?;
        let id: i64 = conn.query_row(
            "INSERT INTO resumes (name, content_md, file_path, is_base)
             VALUES (?, ?, ?, (SELECT count(*) = 0 FROM resumes)) RETURNING id",
            params![name, content, file_path],
            |r| r.get(0),
        )?;
        drop(conn);
        self.get_resume(id)
    }

    fn get_resume(&self, id: i64) -> Result<Resume, DbError> {
        let conn = self.conn()?;
        Ok(conn.query_row(&format!("SELECT {RESUME_COLS} FROM resumes WHERE id = ?"), params![id], row_to_resume)?)
    }

    fn list_resumes(&self) -> Result<Vec<Resume>, DbError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!("SELECT {RESUME_COLS} FROM resumes ORDER BY is_base DESC, id"))?;
        let rows = stmt.query_map([], row_to_resume)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    fn update_resume(&self, id: i64, name: &str, content: &str) -> Result<Resume, DbError> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE resumes SET name = ?, content_md = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
            params![name, content, id],
        )?;
        drop(conn);
        self.get_resume(id)
    }

    fn set_base_resume(&self, id: i64) -> Result<(), DbError> {
        let conn = self.conn()?;
        conn.execute("UPDATE resumes SET is_base = (id = ?)", params![id])?;
        Ok(())
    }

    fn delete_resume(&self, id: i64) -> Result<(), DbError> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM resumes WHERE id = ?", params![id])?;
        Ok(())
    }

    fn save_version(&self, application_id: i64, resume_id: Option<i64>, content: &str, ats_score: i64) -> Result<ResumeVersion, DbError> {
        let conn = self.conn()?;
        let id: i64 = conn.query_row(
            "INSERT INTO resume_versions (application_id, resume_id, content, ats_score) VALUES (?, ?, ?, ?) RETURNING id",
            params![application_id, resume_id, content, ats_score],
            |r| r.get(0),
        )?;
        drop(conn);
        self.get_version(id)
    }

    fn get_version(&self, id: i64) -> Result<ResumeVersion, DbError> {
        let conn = self.conn()?;
        Ok(conn.query_row(&format!("SELECT {VERSION_COLS} FROM resume_versions WHERE id = ?"), params![id], row_to_version)?)
    }

    fn list_versions(&self, application_id: i64) -> Result<Vec<ResumeVersion>, DbError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {VERSION_COLS} FROM resume_versions WHERE application_id = ? ORDER BY id DESC"
        ))?;
        let rows = stmt.query_map(params![application_id], row_to_version)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_conforms() {
        super::super::conformance::run_all(&SqliteRepo::open_in_memory().unwrap());
    }
}
