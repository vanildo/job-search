mod ai;
mod db;
mod resume;
mod sources;

use db::{Application, DbError, NewApplication, Resume, ResumeVersion, StatusChange, Store, UpdateApplication};
use tauri::{Manager, State};

#[tauri::command]
fn list_applications(db: State<Store>) -> Result<Vec<Application>, DbError> {
    db.list()
}

#[tauri::command]
fn add_application(db: State<Store>, app: NewApplication) -> Result<Application, DbError> {
    db.add(app)
}

#[tauri::command]
fn set_status(db: State<Store>, id: i64, status: String) -> Result<Application, DbError> {
    db.set_status(id, &status)
}

#[tauri::command]
async fn import_job(url: String) -> Result<sources::JobData, sources::SourceError> {
    sources::fetch_job(&url).await
}

#[tauri::command]
fn update_application(db: State<Store>, id: i64, update: UpdateApplication) -> Result<Application, DbError> {
    db.update(id, update)
}

#[tauri::command]
fn application_history(db: State<Store>, id: i64) -> Result<Vec<StatusChange>, DbError> {
    db.history(id)
}

#[tauri::command]
fn delete_application(db: State<Store>, id: i64) -> Result<(), DbError> {
    db.delete(id)
}

#[tauri::command]
fn list_resumes(db: State<Store>) -> Result<Vec<Resume>, DbError> {
    db.list_resumes()
}

#[tauri::command]
fn import_resume(db: State<Store>, path: String) -> Result<Resume, String> {
    let path = expand_home(path.trim());
    if path.as_os_str().is_empty() {
        return Err("choose a resume file first".into());
    }
    if !path.is_file() {
        return Err(format!("no file at {}", path.display()));
    }
    let text = resume::import::import_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if text.trim().is_empty() {
        return Err(format!("no text could be read from {} (a scanned PDF needs OCR first)", path.display()));
    }
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Resume");
    db.add_resume(name, &text, Some(&path.display().to_string())).map_err(|e| e.to_string())
}

/// `~` and `~/x` mean the home directory; the webview doesn't expand them for us.
fn expand_home(p: &str) -> std::path::PathBuf {
    if p == "~" || p.starts_with("~/") {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return std::path::Path::new(&home).join(p.trim_start_matches('~').trim_start_matches('/'));
        }
    }
    std::path::PathBuf::from(p)
}

#[tauri::command]
fn save_resume(db: State<Store>, id: i64, name: String, content: String) -> Result<Resume, DbError> {
    db.update_resume(id, &name, &content)
}

#[tauri::command]
fn set_base_resume(db: State<Store>, id: i64) -> Result<(), DbError> {
    db.set_base_resume(id)
}

#[tauri::command]
fn delete_resume(db: State<Store>, id: i64) -> Result<(), DbError> {
    db.delete_resume(id)
}

/// Score a resume against an application's saved job description.
#[tauri::command]
fn score_resume(db: State<Store>, resume_id: i64, application_id: i64) -> Result<resume::ats::Score, String> {
    let r = db.get_resume(resume_id).map_err(|e| e.to_string())?;
    let a = db.get(application_id).map_err(|e| e.to_string())?;
    let jd = a.job_description.filter(|d| !d.trim().is_empty()).ok_or("This application has no job description to score against")?;
    Ok(resume::ats::score(&r.content_md, &jd))
}

// ---- Phase 3: Claude tailoring, versions, export ----

/// Load a resume and the job description of an application, or explain what is missing.
fn load_pair(db: &Store, resume_id: i64, application_id: i64) -> Result<(Resume, String), String> {
    let r = db.get_resume(resume_id).map_err(|e| e.to_string())?;
    let a = db.get(application_id).map_err(|e| e.to_string())?;
    let jd = a
        .job_description
        .filter(|d| !d.trim().is_empty())
        .ok_or("This application has no job description to tailor against")?;
    Ok((r, jd))
}

#[tauri::command]
async fn suggest_changes(db: State<'_, Store>, resume_id: i64, application_id: i64) -> Result<ai::SuggestionSet, String> {
    let (resume, jd) = load_pair(&db, resume_id, application_id)?;
    let source = ai::ClaudeSource::from_settings().map_err(|e| e.to_string())?;
    ai::tailor(&source, &resume.content_md, &jd).await.map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
struct Preview {
    text: String,
    score: resume::ats::Score,
    skipped: Vec<usize>,
}

/// Apply the accepted suggestions to the resume and score the result. Nothing is saved.
#[tauri::command]
fn preview_changes(
    db: State<Store>,
    resume_id: i64,
    application_id: i64,
    accepted: Vec<resume::changes::Suggestion>,
) -> Result<Preview, String> {
    let (resume, jd) = load_pair(&db, resume_id, application_id)?;
    let (text, skipped) = resume::changes::apply(&resume.content_md, &accepted);
    let score = resume::ats::score(&text, &jd);
    Ok(Preview { text, score, skipped })
}

/// Save text as a version for the application, scoring it against the job description.
#[tauri::command]
fn save_version(db: State<Store>, resume_id: i64, application_id: i64, content: String) -> Result<ResumeVersion, String> {
    let (_, jd) = load_pair(&db, resume_id, application_id)?;
    let score = resume::ats::score(&content, &jd).score;
    db.save_version(application_id, Some(resume_id), &content, score as i64).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_versions(db: State<Store>, application_id: i64) -> Result<Vec<ResumeVersion>, DbError> {
    db.list_versions(application_id)
}

/// Write a saved version to `path` as `docx`, `pdf` or `md`. The extension is added if missing.
#[tauri::command]
fn export_version(db: State<Store>, version_id: i64, path: String, format: String) -> Result<String, String> {
    let v = db.get_version(version_id).map_err(|e| e.to_string())?;
    let (ext, bytes) = match format.as_str() {
        "docx" => ("docx", resume::export::to_docx(&v.content)),
        "pdf" => ("pdf", resume::export::to_pdf(&v.content)),
        "md" => ("md", v.content.clone().into_bytes()),
        other => return Err(format!("unsupported export format '{other}' (use docx, pdf or md)")),
    };
    let mut target = expand_home(path.trim());
    if target.as_os_str().is_empty() {
        return Err("enter a file path to export to".into());
    }
    if target.extension().and_then(|e| e.to_str()) != Some(ext) {
        target.set_extension(ext);
    }
    std::fs::write(&target, bytes).map_err(|e| format!("could not write {}: {e}", target.display()))?;
    Ok(target.display().to_string())
}

#[tauri::command]
fn save_api_key(key: String) -> Result<(), ai::AiError> {
    if key.trim().is_empty() {
        return Err(ai::AiError::Keyring("the key is empty".into()));
    }
    ai::save_key(&key)
}

#[tauri::command]
fn clear_api_key() -> Result<(), ai::AiError> {
    ai::clear_key()
}

#[tauri::command]
fn api_key_status() -> ai::KeySource {
    ai::key_source()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store: Store = db::open_from_env(&dir)?;
            app.manage(store);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_applications,
            add_application,
            set_status,
            delete_application,
            update_application,
            application_history,
            import_job,
            list_resumes,
            import_resume,
            save_resume,
            set_base_resume,
            delete_resume,
            score_resume,
            suggest_changes,
            preview_changes,
            save_version,
            list_versions,
            export_version,
            save_api_key,
            clear_api_key,
            api_key_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::expand_home;

    #[test]
    fn expands_home_only_for_tilde_paths() {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap();
        assert_eq!(expand_home("~/cv.pdf"), home.join("cv.pdf"));
        assert_eq!(expand_home("~"), home.join(""));
        assert_eq!(expand_home("/tmp/cv.pdf"), std::path::PathBuf::from("/tmp/cv.pdf"));
        assert_eq!(expand_home("~user/cv.pdf"), std::path::PathBuf::from("~user/cv.pdf"));
    }
}
