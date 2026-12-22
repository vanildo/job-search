//! Claude-backed resume tailoring. The model only *proposes* edits; nothing changes until the user accepts.
use crate::resume::ats::{self, Score};
use crate::resume::changes::{self, Change, Suggestions};
use anthropic::types::messages::{MessageCreateParams, MessageParam, Model};
use anthropic::Client;
use serde::Serialize;

const KEYRING_SERVICE: &str = "job-tracker";
const KEYRING_USER: &str = "anthropic-api-key";

#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("no Anthropic credentials found: save an API key in Settings, set ANTHROPIC_API_KEY, or run `ant auth login`")]
    NoCredentials,
    #[error("Claude request failed: {0}")]
    Api(String),
    #[error("Claude did not return usable suggestions: {0}")]
    Output(String),
    #[error("keyring error: {0}")]
    Keyring(String),
}

impl Serialize for AiError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

const SYSTEM: &str = "You help a job seeker tailor their existing resume to one job posting so it reads clearly to \
applicant tracking systems and recruiters. You propose small, independent edits; the user reviews each one.\n\
\n\
Hard rules:\n\
- Never invent or imply experience, skills, tools, employers, titles, dates, degrees, numbers or achievements that the \
resume does not already state. Only reword, reorder, tighten, or use the job's own terminology for facts already present.\n\
- Use a job keyword only where the resume already shows that skill or work. If the resume gives no evidence for a keyword, \
do not add it: list it under unsupported_keywords instead.\n\
- Each `original` must be copied exactly from the resume (character for character) and be long enough to appear only once. \
Keep edits local: a bullet, a sentence, or a skills line. Do not rewrite the whole resume.\n\
- Keep the resume's language and formatting (Markdown headings and bullets).\n\
- Propose at most 12 edits, most valuable first. Propose none if the resume already fits.";

/// Where suggestions come from. A trait so the orchestration can be tested without the network.
#[allow(async_fn_in_trait)]
pub trait ChangeSource {
    async fn suggest(&self, resume: &str, job_description: &str, missing: &[String]) -> Result<Suggestions, AiError>;
}

pub struct ClaudeSource {
    client: Client,
}

impl ClaudeSource {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// Key saved in the OS keyring wins; otherwise the SDK's environment lookup
    /// (`ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, or an `ant auth login` profile).
    pub fn from_settings() -> Result<Self, AiError> {
        let client = match stored_key()? {
            Some(key) => Client::new(key).map_err(|e| AiError::Api(e.to_string()))?,
            None => Client::from_env().map_err(|_| AiError::NoCredentials)?,
        };
        Ok(Self::new(client))
    }
}

fn user_prompt(resume: &str, jd: &str, missing: &[String]) -> String {
    format!(
        "<job_description>\n{jd}\n</job_description>\n\n<resume>\n{resume}\n</resume>\n\n\
Keywords from the job that a local scan did not find in the resume (add one only if the resume already supports it): {}\n\n\
Propose edits.",
        if missing.is_empty() { "none".to_string() } else { missing.join(", ") }
    )
}

impl ChangeSource for ClaudeSource {
    async fn suggest(&self, resume: &str, jd: &str, missing: &[String]) -> Result<Suggestions, AiError> {
        let params = MessageCreateParams::new(
            Model::ClaudeOpus5_6,
            [MessageParam::user(user_prompt(resume, jd, missing))],
            16000,
        )
        .system(SYSTEM);
        let reply = self
            .client
            .messages()
            .parse::<Suggestions>(params)
            .await
            .map_err(|e| AiError::Api(e.to_string()))?;
        reply.parsed_output.map_err(|e| AiError::Output(e.to_string()))
    }
}

#[derive(Debug, Serialize)]
pub struct SuggestionSet {
    pub baseline: Score,
    pub changes: Vec<Change>,
    pub unsupported_keywords: Vec<String>,
}

/// Score the resume, ask the source for edits, and vet them against the resume.
pub async fn tailor<S: ChangeSource>(source: &S, resume: &str, jd: &str) -> Result<SuggestionSet, AiError> {
    let baseline = ats::score(resume, jd);
    let raw = source.suggest(resume, jd, &baseline.missing).await?;
    Ok(SuggestionSet {
        changes: changes::vet(resume, jd, raw.changes),
        unsupported_keywords: raw.unsupported_keywords,
        baseline,
    })
}

// ---- API key storage ----

fn entry() -> Result<keyring::Entry, AiError> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).map_err(|e| AiError::Keyring(e.to_string()))
}

fn stored_key() -> Result<Option<String>, AiError> {
    match entry()?.get_password() {
        Ok(k) if !k.trim().is_empty() => Ok(Some(k)),
        // No entry, or no usable keyring on this machine: fall back to the environment.
        Ok(_) | Err(keyring::Error::NoEntry) | Err(keyring::Error::NoStorageAccess(_)) | Err(keyring::Error::PlatformFailure(_)) => Ok(None),
        Err(e) => Err(AiError::Keyring(e.to_string())),
    }
}

pub fn save_key(key: &str) -> Result<(), AiError> {
    entry()?.set_password(key.trim()).map_err(|e| AiError::Keyring(e.to_string()))
}

pub fn clear_key() -> Result<(), AiError> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(AiError::Keyring(e.to_string())),
    }
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum KeySource {
    Keyring,
    Environment,
    None,
}

pub fn key_source() -> KeySource {
    if matches!(stored_key(), Ok(Some(_))) {
        KeySource::Keyring
    } else if Client::from_env().is_ok() {
        KeySource::Environment
    } else {
        KeySource::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resume::changes::Suggestion;
    use anthropic::transport::mock::MockHttpClient;
    use anthropic::types::messages::Message;

    const RESUME: &str = "## Experience\nBuilt backend services in Python.\n## Skills\nPython, SQL, Rust\n";
    const JD: &str = "Rust engineer. Rust and Kubernetes services.";

    struct Fake(Suggestions);
    impl ChangeSource for Fake {
        async fn suggest(&self, _: &str, _: &str, _: &[String]) -> Result<Suggestions, AiError> {
            Ok(self.0.clone())
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn tailor_vets_what_the_model_returns() {
        let fake = Fake(Suggestions {
            changes: vec![
                Suggestion { original: "Built backend services in Python.".into(), replacement: "Built Rust and Kubernetes backend services in Python.".into(), reason: "keywords".into() },
                Suggestion { original: "text that is not in the resume".into(), replacement: "x".into(), reason: "bad".into() },
            ],
            unsupported_keywords: vec!["kubernetes".into()],
        });
        let set = tailor(&fake, RESUME, JD).await.unwrap();
        assert_eq!(set.changes.len(), 1, "unappliable suggestion is dropped");
        assert!(set.changes[0].warnings.iter().any(|w| w.contains("kubernetes")), "{:?}", set.changes[0].warnings);
        assert_eq!(set.unsupported_keywords, vec!["kubernetes"]);
        assert!(set.baseline.missing.contains(&"kubernetes".to_string()));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn claude_source_parses_structured_reply() {
        let api = MockHttpClient::new();
        let json = r#"{"changes":[{"original":"Built backend services in Python.","replacement":"Developed backend services in Python.","reason":"stronger verb"}],"unsupported_keywords":["kubernetes"]}"#;
        api.push_message(Message::mock(json));
        let source = ClaudeSource::new(api.client());
        let s = source.suggest(RESUME, JD, &["kubernetes".to_string()]).await.unwrap();
        assert_eq!(s.changes.len(), 1);
        assert_eq!(s.unsupported_keywords, vec!["kubernetes"]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn claude_source_reports_unusable_output() {
        let api = MockHttpClient::new();
        api.push_message(Message::mock("sorry, I can't help with that"));
        let err = ClaudeSource::new(api.client()).suggest(RESUME, JD, &[]).await.unwrap_err();
        assert!(matches!(err, AiError::Output(_)), "{err}");
    }

    #[test]
    fn prompt_includes_resume_job_and_gaps() {
        let p = user_prompt("R", "J", &["a".into(), "b".into()]);
        assert!(p.contains("<resume>\nR") && p.contains("<job_description>\nJ") && p.contains("a, b"));
    }
}
