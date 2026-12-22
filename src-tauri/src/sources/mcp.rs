//! Optional job source that asks a user-configured MCP server (for example a community LinkedIn server).
//! Off by default. The server command, tool name and argument name are all configurable because
//! community servers differ.
use super::{JobData, JobSource, SourceError};
use rmcp::model::CallToolRequestParams;
use rmcp::transport::TokioChildProcess;
use rmcp::ServiceExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

pub const SETTING_KEY: &str = "mcp_config";
const KEYRING_SERVICE: &str = "job-tracker";
const KEYRING_ENV_USER: &str = "mcp-env";
/// What the UI shows in place of a saved secret value, and what it sends back to mean "unchanged".
pub const MASK: &str = "********";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpConfig {
    /// Must be switched on explicitly; scraping LinkedIn may break its terms of service.
    pub enabled: bool,
    pub command: String,
    pub args: Vec<String>,
    /// Name of the tool that returns one job's details.
    pub tool: String,
    /// Name of that tool's argument that takes the job id.
    pub id_argument: String,
    pub timeout_secs: u64,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            command: String::new(),
            args: Vec::new(),
            tool: "get_job_details".into(),
            id_argument: "job_id".into(),
            timeout_secs: 90,
        }
    }
}

impl McpConfig {
    pub fn is_usable(&self) -> bool {
        self.enabled && !self.command.trim().is_empty()
    }
}

pub type EnvVars = Vec<(String, String)>;

// ---- environment variables (may hold session cookies, so they live in the OS keyring) ----

fn env_entry() -> Result<keyring::Entry, SourceError> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_ENV_USER).map_err(|e| SourceError::Mcp(format!("keyring: {e}")))
}

pub fn load_env() -> EnvVars {
    env_entry()
        .and_then(|e| e.get_password().map_err(|e| SourceError::Mcp(e.to_string())))
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

pub fn save_env(vars: &EnvVars) -> Result<(), SourceError> {
    let entry = env_entry()?;
    if vars.is_empty() {
        let _ = entry.delete_credential();
        return Ok(());
    }
    let json = serde_json::to_string(vars).map_err(|e| SourceError::Mcp(e.to_string()))?;
    entry.set_password(&json).map_err(|e| {
        SourceError::Mcp(format!("could not store the variables in the system keyring ({e}); remove them or start a keyring service"))
    })
}

/// Parse `KEY=value` lines. A value equal to [`MASK`] keeps the stored value for that key.
pub fn parse_env_text(text: &str, existing: &[(String, String)]) -> Result<EnvVars, SourceError> {
    let mut out: EnvVars = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (k, v) = line
            .split_once('=')
            .ok_or_else(|| SourceError::Mcp(format!("'{line}' is not KEY=value")))?;
        let k = k.trim();
        if k.is_empty() || k.contains(char::is_whitespace) {
            return Err(SourceError::Mcp(format!("'{k}' is not a valid variable name")));
        }
        let v = if v.trim() == MASK {
            existing.iter().find(|(ek, _)| ek == k).map(|(_, ev)| ev.clone()).unwrap_or_default()
        } else {
            v.trim().to_string()
        };
        out.retain(|(ek, _)| ek != k);
        out.push((k.to_string(), v));
    }
    Ok(out)
}

// ---- reading the job id out of a link ----

/// `/jobs/view/4504060461/`, `/jobs/view/senior-dev-at-acme-4504060461`, or `?currentJobId=4504060461`.
pub fn job_id_from_url(url: &str) -> Option<String> {
    let u = reqwest::Url::parse(url.trim()).ok()?;
    if let Some((_, id)) = u.query_pairs().find(|(k, v)| k == "currentJobId" && v.chars().all(|c| c.is_ascii_digit()) && !v.is_empty()) {
        return Some(id.into_owned());
    }
    let segments: Vec<&str> = u.path_segments()?.filter(|s| !s.is_empty()).collect();
    let after_view = segments.iter().position(|s| *s == "view").and_then(|i| segments.get(i + 1))?;
    let digits: String = after_view.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
    (digits.len() >= 5).then_some(digits)
}

// ---- turning whatever the server returns into a job ----

fn norm(key: &str) -> String {
    key.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

fn as_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Object(o) => o.get("name").or_else(|| o.get("text")).and_then(as_text),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Depth-first search for the first value stored under one of `keys` (compared ignoring case and punctuation).
fn find_field(v: &Value, keys: &[&str], depth: usize) -> Option<String> {
    if depth > 4 {
        return None;
    }
    match v {
        Value::Object(o) => {
            for (k, val) in o {
                if keys.contains(&norm(k).as_str()) {
                    if let Some(t) = as_text(val) {
                        return Some(t);
                    }
                }
            }
            o.values().find_map(|val| find_field(val, keys, depth + 1))
        }
        Value::Array(a) => a.iter().find_map(|val| find_field(val, keys, depth + 1)),
        _ => None,
    }
}

fn longest_string(v: &Value, depth: usize) -> Option<String> {
    if depth > 5 {
        return None;
    }
    match v {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Object(o) => o.values().filter_map(|x| longest_string(x, depth + 1)).max_by_key(|s| s.chars().count()),
        Value::Array(a) => a.iter().filter_map(|x| longest_string(x, depth + 1)).max_by_key(|s| s.chars().count()),
        _ => None,
    }
}

/// Map a server's result onto a job. Returns `None` when nothing recognisable is in it.
pub fn job_from_value(v: &Value, url: &str) -> Option<JobData> {
    let position = find_field(v, &["title", "jobtitle", "position", "role"], 0).unwrap_or_default();
    let company = find_field(v, &["company", "companyname", "organization", "employer", "hiringorganization"], 0).unwrap_or_default();
    let mut description = find_field(v, &["description", "jobdescription", "about", "aboutthejob", "details", "content", "text"], 0);
    if description.as_deref().map_or(true, |d| d.chars().count() < 80) {
        if let Some(long) = longest_string(v, 0).filter(|s| s.chars().count() >= 80) {
            description = Some(long);
        }
    }
    if position.is_empty() && company.is_empty() && description.is_none() {
        return None;
    }
    Some(JobData {
        partial: position.is_empty() || company.is_empty(),
        company,
        position,
        url: url.to_string(),
        location: find_field(v, &["location", "joblocation", "formattedlocation"], 0),
        salary: find_field(v, &["salary", "compensation", "pay", "basesalary"], 0),
        job_description: description,
    })
}

// ---- talking to the server ----

fn spawn_client_transport(cfg: &McpConfig, env: &EnvVars) -> Result<TokioChildProcess, SourceError> {
    if cfg.command.trim().is_empty() {
        return Err(SourceError::Mcp("no command is configured for the MCP server".into()));
    }
    let mut cmd = tokio::process::Command::new(cfg.command.trim());
    cmd.args(&cfg.args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    TokioChildProcess::new(cmd).map_err(|e| SourceError::Mcp(format!("could not start '{}': {e}", cfg.command)))
}

async fn within<T>(secs: u64, what: &str, fut: impl std::future::Future<Output = T>) -> Result<T, SourceError> {
    tokio::time::timeout(Duration::from_secs(secs.max(1)), fut)
        .await
        .map_err(|_| SourceError::Mcp(format!("{what} timed out after {secs} s")))
}

fn result_text(r: &rmcp::model::CallToolResult) -> String {
    r.content.iter().filter_map(|c| c.as_text()).map(|t| t.text.as_str()).collect::<Vec<_>>().join("\n")
}

/// Fetch one job through the MCP server.
pub async fn fetch_job(cfg: &McpConfig, env: &EnvVars, url: &str) -> Result<JobData, SourceError> {
    let id = job_id_from_url(url)
        .ok_or_else(|| SourceError::Mcp("could not find a job id in that link (expected .../jobs/view/<id>)".into()))?;
    let transport = spawn_client_transport(cfg, env)?;
    let client = within(cfg.timeout_secs, "starting the MCP server", ().serve(transport))
        .await?
        .map_err(|e| SourceError::Mcp(format!("the MCP server did not start properly: {e}")))?;

    let mut args = serde_json::Map::new();
    args.insert(cfg.id_argument.clone(), Value::String(id));
    let call = client.call_tool(CallToolRequestParams::new(cfg.tool.clone()).with_arguments(args));
    let outcome = within(cfg.timeout_secs, "the MCP tool call", call).await;
    let _ = client.cancel().await;
    let result = outcome?.map_err(|e| SourceError::Mcp(format!("tool '{}' failed: {e}", cfg.tool)))?;

    let text = result_text(&result);
    if result.is_error == Some(true) {
        return Err(SourceError::Mcp(format!("the MCP server reported an error: {}", text.trim())));
    }
    let value = result
        .structured_content
        .clone()
        .or_else(|| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or(Value::String(text));
    job_from_value(&value, url).ok_or_else(|| SourceError::Mcp("the MCP server's answer had no job details I could read".into()))
}

/// The configured MCP server as a [`JobSource`].
pub struct McpSource {
    pub cfg: McpConfig,
    pub env: EnvVars,
}

impl JobSource for McpSource {
    async fn fetch(&self, url: &str) -> Result<JobData, SourceError> {
        fetch_job(&self.cfg, &self.env, url).await
    }
}

#[derive(Debug, Serialize, PartialEq)]
pub struct TestReport {
    pub tools: Vec<String>,
    pub tool_found: bool,
}

/// Start the server and list its tools, to check the command and the configured tool name.
pub async fn test_connection(cfg: &McpConfig, env: &EnvVars) -> Result<TestReport, SourceError> {
    let transport = spawn_client_transport(cfg, env)?;
    let client = within(cfg.timeout_secs, "starting the MCP server", ().serve(transport))
        .await?
        .map_err(|e| SourceError::Mcp(format!("the MCP server did not start properly: {e}")))?;
    let tools = within(cfg.timeout_secs, "listing tools", client.list_all_tools()).await;
    let _ = client.cancel().await;
    let tools: Vec<String> = tools?.map_err(|e| SourceError::Mcp(format!("could not list tools: {e}")))?.into_iter().map(|t| t.name.to_string()).collect();
    Ok(TestReport { tool_found: tools.iter().any(|t| *t == cfg.tool), tools })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn job_ids_come_from_the_usual_link_shapes() {
        assert_eq!(job_id_from_url("https://www.linkedin.com/jobs/view/4504060461/").as_deref(), Some("4504060461"));
        assert_eq!(job_id_from_url("https://br.linkedin.com/jobs/view/engenheiro-de-ia-at-premiersoft-4504060461?x=1").as_deref(), Some("4504060461"));
        assert_eq!(job_id_from_url("https://www.linkedin.com/jobs/search/?currentJobId=4504060461&k=rust").as_deref(), Some("4504060461"));
        assert_eq!(job_id_from_url("https://www.linkedin.com/in/someone"), None);
        assert_eq!(job_id_from_url("not a url"), None);
    }

    #[test]
    fn maps_nested_json_with_varied_key_names() {
        let v = json!({"job": {"jobTitle": "Dev", "companyName": {"name": "Acme"}, "formatted_location": "Lisboa",
                               "jobDescription": "x".repeat(120)}});
        let j = job_from_value(&v, "u").unwrap();
        assert_eq!((j.position.as_str(), j.company.as_str()), ("Dev", "Acme"));
        assert_eq!(j.location.as_deref(), Some("Lisboa"));
        assert!(!j.partial && j.job_description.unwrap().len() == 120);
    }

    #[test]
    fn falls_back_to_the_longest_string_for_the_description() {
        let v = json!({"title": "Dev", "company": "Acme", "sections": {"posting": "y".repeat(200), "other": "short"}});
        assert_eq!(job_from_value(&v, "u").unwrap().job_description.unwrap().len(), 200);
    }

    #[test]
    fn plain_text_answers_become_a_partial_description() {
        let j = job_from_value(&Value::String("Great job. ".repeat(20)), "u").unwrap();
        assert!(j.partial && j.position.is_empty() && j.job_description.is_some());
        assert!(job_from_value(&json!({}), "u").is_none());
        assert!(job_from_value(&json!({"x": 1}), "u").is_none());
    }

    #[test]
    fn env_text_parses_masks_and_rejects_nonsense() {
        let existing = vec![("LI_AT".to_string(), "secret".to_string())];
        let parsed = parse_env_text("# comment\nLI_AT=********\nOTHER = 1 \n\n", &existing).unwrap();
        assert_eq!(parsed, vec![("LI_AT".into(), "secret".into()), ("OTHER".into(), "1".into())]);
        assert!(parse_env_text("NOEQUALS", &[]).is_err());
        assert!(parse_env_text("BAD NAME=1", &[]).is_err());
        assert_eq!(parse_env_text("A=1\nA=2", &[]).unwrap(), vec![("A".into(), "2".into())]);
    }

    #[test]
    fn disabled_or_commandless_configs_are_not_usable() {
        let mut c = McpConfig::default();
        assert!(!c.is_usable());
        c.enabled = true;
        assert!(!c.is_usable());
        c.command = "uvx".into();
        assert!(c.is_usable());
    }

    // ---- end to end against a fake server speaking MCP over stdio ----

    fn python() -> Option<&'static str> {
        ["python3", "python"].into_iter().find(|p| std::process::Command::new(p).arg("--version").output().is_ok())
    }

    fn fake(mode: &str) -> Option<(McpConfig, EnvVars)> {
        let py = python()?;
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fake_mcp_server.py");
        let cfg = McpConfig { enabled: true, command: py.into(), args: vec![script.into()], timeout_secs: 20, ..Default::default() };
        Some((cfg, vec![("FAKE_MCP_MODE".into(), mode.into()), ("FAKE_SECRET".into(), "TOKEN".into())]))
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fetches_a_job_from_a_stdio_server() {
        let Some((cfg, env)) = fake("json") else { return };
        let j = fetch_job(&cfg, &env, "https://www.linkedin.com/jobs/view/4504060461/").await.unwrap();
        assert_eq!((j.position.as_str(), j.company.as_str()), ("Engenheiro de IA", "Acme"));
        assert_eq!(j.location.as_deref(), Some("Brasil"));
        assert!(j.job_description.unwrap().starts_with("Sobre a vaga"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sends_the_configured_argument_name_and_environment() {
        let Some((mut cfg, env)) = fake("echo_args") else { return };
        cfg.id_argument = "id".into();
        let j = fetch_job(&cfg, &env, "https://www.linkedin.com/jobs/view/4504060461/").await.unwrap();
        let d = j.job_description.unwrap();
        assert!(d.contains(r#"{"id": "4504060461"}"#), "{d}");
        assert!(d.ends_with("TOKEN"), "environment variables reach the server process");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn server_errors_and_bad_links_become_clear_errors() {
        let Some((cfg, env)) = fake("error") else { return };
        let e = fetch_job(&cfg, &env, "https://www.linkedin.com/jobs/view/4504060461/").await.unwrap_err().to_string();
        assert!(e.contains("not logged in"), "{e}");
        let e = fetch_job(&cfg, &env, "https://www.linkedin.com/in/someone").await.unwrap_err().to_string();
        assert!(e.contains("job id"), "{e}");
        let missing = McpConfig { enabled: true, command: "definitely-not-a-real-command-xyz".into(), ..Default::default() };
        let e = fetch_job(&missing, &vec![], "https://www.linkedin.com/jobs/view/4504060461/").await.unwrap_err().to_string();
        assert!(e.contains("could not start"), "{e}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn connection_test_lists_tools_and_checks_the_configured_name() {
        let Some((mut cfg, env)) = fake("json") else { return };
        let r = test_connection(&cfg, &env).await.unwrap();
        assert_eq!(r, TestReport { tools: vec!["get_job_details".into()], tool_found: true });
        cfg.tool = "nope".into();
        assert!(!test_connection(&cfg, &env).await.unwrap().tool_found);
    }
}
