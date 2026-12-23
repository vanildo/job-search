mod ai;
mod db;
mod export;
mod reminders;
mod resume;
mod stats;
mod sources;

use ai::provider::{self, Provider, ProviderConfig};
use db::{Application, DbError, NewApplication, Reminder, Resume, ResumeVersion, StatusChange, Store, UpdateApplication};
use tauri_plugin_notification::NotificationExt;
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

fn load_mcp_config(db: &Store) -> sources::mcp::McpConfig {
    db.get_setting(sources::mcp::SETTING_KEY)
        .ok()
        .flatten()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// Read a job from its public page; for LinkedIn links, fall back to the opt-in MCP server when the page
/// fails or has no description.
#[tauri::command]
async fn import_job(db: State<'_, Store>, url: String) -> Result<sources::JobData, sources::SourceError> {
    let cfg = load_mcp_config(&db);
    let mcp = cfg.is_usable().then(|| sources::mcp::McpSource { cfg, env: sources::mcp::load_env() });
    sources::import(&sources::WebSource, mcp.as_ref(), &url).await
}

/// Settings for the optional MCP source. Secret values are never sent to the UI.
#[derive(serde::Serialize)]
struct McpSettings {
    config: sources::mcp::McpConfig,
    /// One `KEY=********` line per stored variable.
    env_text: String,
}

#[tauri::command]
fn get_mcp_config(db: State<Store>) -> McpSettings {
    let env_text = sources::mcp::load_env().iter().map(|(k, _)| format!("{k}={}", sources::mcp::MASK)).collect::<Vec<_>>().join("\n");
    McpSettings { config: load_mcp_config(&db), env_text }
}

#[tauri::command]
fn save_mcp_config(db: State<Store>, config: sources::mcp::McpConfig, env_text: String) -> Result<(), String> {
    if config.enabled && config.command.trim().is_empty() {
        return Err("enter the command that starts the MCP server before turning it on".into());
    }
    if config.tool.trim().is_empty() || config.id_argument.trim().is_empty() {
        return Err("the tool name and the id argument name are required".into());
    }
    if !(5..=600).contains(&config.timeout_secs) {
        return Err("the timeout must be between 5 and 600 seconds".into());
    }
    let env = sources::mcp::parse_env_text(&env_text, &sources::mcp::load_env()).map_err(|e| e.to_string())?;
    sources::mcp::save_env(&env).map_err(|e| e.to_string())?;
    let json = serde_json::to_string(&config).map_err(|e| e.to_string())?;
    db.set_setting(sources::mcp::SETTING_KEY, &json).map_err(|e| e.to_string())
}

/// Start the saved server and list its tools, whether or not it is switched on.
#[tauri::command]
async fn test_mcp(db: State<'_, Store>) -> Result<sources::mcp::TestReport, String> {
    let cfg = load_mcp_config(&db);
    sources::mcp::test_connection(&cfg, &sources::mcp::load_env()).await.map_err(|e| e.to_string())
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
    write_resume(&v.content, &path, &format)
}

/// Like `export_version`, for tailored text that hasn't been saved as a version.
#[tauri::command]
fn export_resume(content: String, path: String, format: String) -> Result<String, String> {
    write_resume(&content, &path, &format)
}

fn write_resume(content: &str, path: &str, format: &str) -> Result<String, String> {
    let (ext, bytes) = match format {
        "docx" => ("docx", resume::export::to_docx(content)),
        "pdf" => ("pdf", resume::export::to_pdf(content)),
        "md" => ("md", content.as_bytes().to_vec()),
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

// ---- Phase 4: dashboard, reminders, export ----

const DEFAULT_WEEKLY_GOAL: u32 = 5;

fn weekly_goal(db: &Store) -> u32 {
    db.get_setting("weekly_goal").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_WEEKLY_GOAL)
}

#[tauri::command]
fn dashboard_stats(db: State<Store>) -> Result<stats::Stats, DbError> {
    let apps = db.list()?;
    let history = db.all_history()?;
    Ok(stats::compute(&apps, &history, chrono::Utc::now(), weekly_goal(&db)))
}

#[tauri::command]
fn set_weekly_goal(db: State<Store>, goal: u32) -> Result<(), DbError> {
    if goal == 0 || goal > 1000 {
        return Err(DbError::Invalid("the weekly goal must be between 1 and 1000".into()));
    }
    db.set_setting("weekly_goal", &goal.to_string())
}

#[tauri::command]
fn list_reminders(db: State<Store>, open_only: bool) -> Result<Vec<Reminder>, DbError> {
    db.list_reminders(open_only)
}

#[tauri::command]
fn add_reminder(db: State<Store>, application_id: i64, due_at: String, note: String) -> Result<Reminder, DbError> {
    db.add_reminder(application_id, &due_at, &note)
}

#[tauri::command]
fn set_reminder_done(db: State<Store>, id: i64, done: bool) -> Result<(), DbError> {
    db.set_reminder_done(id, done)
}

#[tauri::command]
fn delete_reminder(db: State<Store>, id: i64) -> Result<(), DbError> {
    db.delete_reminder(id)
}

/// Write all opportunities to a CSV file. Returns the path written.
#[tauri::command]
fn export_csv(db: State<Store>, path: String) -> Result<String, String> {
    let mut target = expand_home(path.trim());
    if target.as_os_str().is_empty() {
        return Err("enter a file path to export to".into());
    }
    if target.extension().and_then(|e| e.to_str()) != Some("csv") {
        target.set_extension("csv");
    }
    let csv = export::applications_csv(&db.list().map_err(|e| e.to_string())?);
    std::fs::write(&target, csv).map_err(|e| format!("could not write {}: {e}", target.display()))?;
    Ok(target.display().to_string())
}

/// Copy the whole database to a file. Returns the path written.
#[tauri::command]
fn backup_database(db: State<Store>, path: String) -> Result<String, String> {
    let target = expand_home(path.trim());
    if target.as_os_str().is_empty() {
        return Err("enter a file path for the backup".into());
    }
    db.backup_to(&target).map_err(|e| e.to_string())?;
    Ok(target.display().to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store: Store = db::open_from_env(&dir)?;
            app.manage(store.clone());
            let handle = app.handle().clone();
            reminders::spawn_notifier(store, move |title, body| {
                handle.notification().builder().title(title).body(body).show().is_ok()
            });
            app.manage(AiSettings(dir.join("ai_provider.json")));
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
            get_mcp_config,
            save_mcp_config,
            test_mcp,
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
            export_resume,
            get_ai_provider,
            save_ai_provider,
            save_api_key,
            clear_api_key,
            api_key_status,
            dashboard_stats,
            set_weekly_goal,
            list_reminders,
            add_reminder,
            set_reminder_done,
            delete_reminder,
            export_csv,
            backup_database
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
