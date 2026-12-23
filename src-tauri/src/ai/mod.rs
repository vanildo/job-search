//! LLM-backed resume tailoring. The model only *proposes* edits; nothing changes until the user accepts.
pub mod keys;
pub mod provider;

use crate::resume::ats::{self, Score};
use crate::resume::changes::{self, Change, Suggestions};
use anthropic::types::messages::{MessageCreateParams, MessageParam, Model, StopReason};
use anthropic::error::RequestError;
use anthropic::{CallError, Client};
use provider::Provider;
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("no Anthropic credentials found: save an API key in Settings, set ANTHROPIC_API_KEY, or run `ant auth login`")]
    NoCredentials,
    #[error("AI request failed: {0}")]
    Api(String),
    #[error("the model did not return usable suggestions: {0}")]
    Output(String),
    #[error("AI provider settings: {0}")]
    Config(String),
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

/// Asks any provider that speaks the Anthropic Messages API.
pub struct MessagesSource {
    client: Client,
    model: Model,
    structured_output: bool,
}

impl MessagesSource {
    pub fn new(client: Client, model: Model, structured_output: bool) -> Self {
        Self { client, model, structured_output }
    }

    pub fn from_provider(provider: &dyn Provider) -> Result<Self, AiError> {
        Ok(Self::new(provider.client()?, provider.model(), provider.structured_output()))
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

impl ChangeSource for MessagesSource {
    async fn suggest(&self, resume: &str, jd: &str, missing: &[String]) -> Result<Suggestions, AiError> {
        let messages = [MessageParam::user(user_prompt(resume, jd, missing))];
        let params = MessageCreateParams::new(self.model.clone(), messages, 16000);
        if self.structured_output {
            let reply = self
                .client
                .messages()
                .parse::<Suggestions>(params.system(SYSTEM))
                .await
                .map_err(request_error)?;
            return reply.parsed_output.map_err(|e| AiError::Output(e.to_string()));
        }
        let reply = self
            .client
            .messages()
            .create(params.system(system_with_schema()?))
            .await
            .map_err(request_error)?;
        if reply.stop_reason == Some(StopReason::MaxTokens) {
            return Err(AiError::Output("the reply was cut off before it finished".into()));
        }
        parse_reply(&reply.text())
    }
}

/// For servers that ignore `output_config.format`: ask for the JSON in words.
fn system_with_schema() -> Result<String, AiError> {
    let schema = serde_json::to_string(&schemars::schema_for!(Suggestions)).map_err(|e| AiError::Output(e.to_string()))?;
    Ok(format!("{SYSTEM}\n\nReply with only a JSON object matching this JSON Schema, with no other text:\n{schema}"))
}

/// Find the suggestions in free text, which may wrap them in reasoning, prose or a code fence.
fn parse_reply(text: &str) -> Result<Suggestions, AiError> {
    let answer = text.rsplit("</think>").next().unwrap_or(text);
    answer
        .match_indices('{')
        .find_map(|(i, _)| serde_json::Deserializer::from_str(&answer[i..]).into_iter::<Suggestions>().next()?.ok())
        .ok_or_else(|| AiError::Output("the reply held no JSON in the expected shape".into()))
}

/// `Client::from_env` succeeds without any credential, so a missing one only shows up on the request.
fn request_error(e: CallError) -> AiError {
    match e {
        CallError::Request(RequestError::MissingCredentials { .. }) => AiError::NoCredentials,
        e => AiError::Api(e.to_string()),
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

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum KeySource {
    Keyring,
    Environment,
    None,
}

pub async fn key_source(provider: &dyn Provider) -> KeySource {
    if matches!(keys::load(&provider.key_account()), Ok(Some(_))) {
        return KeySource::Keyring;
    }
    if !provider.uses_environment() {
        return KeySource::None;
    }
    match Client::from_env() {
        Ok(client) if client.authorization().await.is_ok() => KeySource::Environment,
        _ => KeySource::None,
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

    fn claude(client: Client) -> MessagesSource {
        MessagesSource::new(client, Model::ClaudeOpus5_6, true)
    }

    fn local(client: Client) -> MessagesSource {
        MessagesSource::new(client, Model::from("qwen3"), false)
    }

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
        let source = claude(api.client());
        let s = source.suggest(RESUME, JD, &["kubernetes".to_string()]).await.unwrap();
        assert_eq!(s.changes.len(), 1);
        assert_eq!(s.unsupported_keywords, vec!["kubernetes"]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn claude_source_reports_unusable_output() {
        let api = MockHttpClient::new();
        api.push_message(Message::mock("sorry, I can't help with that"));
        let err = claude(api.client()).suggest(RESUME, JD, &[]).await.unwrap_err();
        assert!(matches!(err, AiError::Output(_)), "{err}");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn request_without_credential_is_reported_as_such() {
        let client = Client::builder().http_client(MockHttpClient::new()).build().unwrap();
        let err = claude(client).suggest(RESUME, JD, &[]).await.unwrap_err();
        assert!(matches!(err, AiError::NoCredentials), "{err}");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn compatible_source_sends_the_schema_in_the_prompt() {
        let api = MockHttpClient::new();
        api.push_message(Message::mock(
            "<think>maybe {\"changes\":[]}</think>Here you go:\n```json\n{\"changes\":[],\"unsupported_keywords\":[\"kubernetes\"]}\n```",
        ));
        let s = local(api.client()).suggest(RESUME, JD, &[]).await.unwrap();
        assert_eq!(s.unsupported_keywords, vec!["kubernetes"]);
        let body = api.last_request().json();
        assert_eq!(body["model"], "qwen3");
        assert!(body.get("output_config").is_none(), "{body}");
        assert!(body["system"].as_str().unwrap().contains("unsupported_keywords"));
    }

    #[test]
    fn reply_without_the_expected_json_is_rejected() {
        for text in ["no json here", "{\"changes\":[", "{\"other\":1}"] {
            assert!(matches!(parse_reply(text), Err(AiError::Output(_))), "{text}");
        }
    }

    /// `LIVE_LLM_MODEL=<id> cargo test live_compatible -- --ignored` against a running LM Studio
    /// (or set `LIVE_LLM_URL` for another server).
    #[tokio::test(flavor = "current_thread")]
    #[ignore = "needs a running local model server"]
    async fn live_compatible_provider() {
        let config = provider::ProviderConfig {
            kind: provider::ProviderKind::LmStudio,
            base_url: std::env::var("LIVE_LLM_URL").unwrap_or_default(),
            model: std::env::var("LIVE_LLM_MODEL").expect("set LIVE_LLM_MODEL"),
        };
        let source = MessagesSource::from_provider(&*provider::create(&config).unwrap()).unwrap();
        let set = tailor(&source, RESUME, JD).await.unwrap();
        println!("{set:#?}");
    }

    #[test]
    fn prompt_includes_resume_job_and_gaps() {
        let p = user_prompt("R", "J", &["a".into(), "b".into()]);
        assert!(p.contains("<resume>\nR") && p.contains("<job_description>\nJ") && p.contains("a, b"));
    }
}
