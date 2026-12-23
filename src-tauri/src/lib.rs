mod ai;
mod db;
mod resume;
mod sources;

use ai::provider::{self, Provider, ProviderConfig};
use db::{Application, DbError, NewApplication, Resume, ResumeVersion, Store};
use std::path::PathBuf;
use tauri::{Manager, State};

/// Where the AI provider choice is saved.
struct AiSettings(PathBuf);

fn current_provider(settings: &AiSettings) -> Result<Box<dyn Provider>, ai::AiError> {
    provider::create(&ProviderConfig::load(&settings.0)?)
}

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
async fn suggest_changes(
    db: State<'_, Store>,
    settings: State<'_, AiSettings>,
    resume_id: i64, application_id: i64,
) -> Result<ai::SuggestionSet, String> {
    let (resume, jd) = load_pair(&db, resume_id, application_id)?;
    let provider = current_provider(&settings).map_err(|e| e.to_string())?;
    let source = ai::MessagesSource::from_provider(&*provider).map_err(|e| e.to_string())?;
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
    let mut target = std::path::PathBuf::from(path.trim());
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
fn get_ai_provider(settings: State<AiSettings>) -> Result<ProviderConfig, ai::AiError> {
    ProviderConfig::load(&settings.0)
}

#[tauri::command]
fn save_ai_provider(settings: State<AiSettings>, config: ProviderConfig) -> Result<(), ai::AiError> {
    config.save(&settings.0)
}

#[tauri::command]
fn save_api_key(settings: State<AiSettings>, key: String) -> Result<(), ai::AiError> {
    if key.trim().is_empty() {
        return Err(ai::AiError::Keyring("the key is empty".into()));
    }
    ai::keys::save(&current_provider(&settings)?.key_account(), &key)
}

#[tauri::command]
fn clear_api_key(settings: State<AiSettings>) -> Result<(), ai::AiError> {
    ai::keys::clear(&current_provider(&settings)?.key_account())
}

#[tauri::command]
async fn api_key_status(settings: State<'_, AiSettings>) -> Result<ai::KeySource, ai::AiError> {
    let provider = current_provider(&settings)?;
    Ok(ai::key_source(&*provider).await)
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
            app.manage(AiSettings(dir.join("ai_provider.json")));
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
            score_resume,
            suggest_changes,
            preview_changes,
            save_version,
            list_versions,
            export_version,
            get_ai_provider,
            save_ai_provider,
            save_api_key,
            clear_api_key,
            api_key_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
