mod db;
mod resume;
mod sources;

use db::{Application, DbError, NewApplication, Resume, Store};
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
fn delete_application(db: State<Store>, id: i64) -> Result<(), DbError> {
    db.delete(id)
}

#[tauri::command]
fn list_resumes(db: State<Store>) -> Result<Vec<Resume>, DbError> {
    db.list_resumes()
}

#[tauri::command]
fn import_resume(db: State<Store>, path: String) -> Result<Resume, String> {
    let p = std::path::Path::new(&path);
    let text = resume::import::import_file(p).map_err(|e| e.to_string())?;
    let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("Resume");
    db.add_resume(name, &text, Some(&path)).map_err(|e| e.to_string())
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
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
            import_job,
            list_resumes,
            import_resume,
            save_resume,
            set_base_resume,
            delete_resume,
            score_resume
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
