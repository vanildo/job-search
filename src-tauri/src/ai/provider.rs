//! Which API answers the requests: Anthropic, or any server that speaks its Messages API.
use super::{AiError, keys};
use anthropic::Client;
use anthropic::types::messages::Model;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

/// Local models can take far longer than the SDK's 10 minute default.
const COMPATIBLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Ollama and LM Studio ignore the token, but the SDK refuses to send a request without one.
const PLACEHOLDER_TOKEN: &str = "local";

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    #[default]
    Anthropic,
    Ollama,
    LmStudio,
    /// Any other Anthropic-compatible server or gateway.
    Custom,
}

/// The user's choice, saved as JSON in the app data dir. It holds no secrets.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    /// Ignored for Anthropic. Blank means the default port for Ollama and LM Studio.
    pub base_url: String,
    /// Ignored for Anthropic.
    pub model: String,
}

impl ProviderConfig {
    /// A missing file means Anthropic.
    pub fn load(path: &Path) -> Result<Self, AiError> {
        match std::fs::read_to_string(path) {
            Ok(json) => serde_json::from_str(&json).map_err(|e| AiError::Config(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(AiError::Config(format!("{}: {e}", path.display()))),
        }
    }

    /// Rejects settings the factory can't build a provider from.
    pub fn save(&self, path: &Path) -> Result<(), AiError> {
        create(self)?;
        let json = serde_json::to_string_pretty(self).map_err(|e| AiError::Config(e.to_string()))?;
        std::fs::write(path, json).map_err(|e| AiError::Config(format!("{}: {e}", path.display())))
    }
}

pub trait Provider: Send + Sync {
    fn model(&self) -> Model;
    /// Keyring account of this provider's key. A key is never shared between servers.
    fn key_account(&self) -> String;
    /// A client with this provider's address and credentials.
    fn client(&self) -> Result<Client, AiError>;
    /// Whether the server enforces `output_config.format`. If not, the schema goes in the prompt.
    fn structured_output(&self) -> bool;
    /// Whether the SDK's environment credentials apply when no key is saved.
    fn uses_environment(&self) -> bool;
}

/// The factory: one provider for the saved settings.
pub fn create(config: &ProviderConfig) -> Result<Box<dyn Provider>, AiError> {
    let (name, default_url) = match config.kind {
        ProviderKind::Anthropic => return Ok(Box::new(Anthropic)),
        ProviderKind::Ollama => ("Ollama", "http://localhost:11434"),
        ProviderKind::LmStudio => ("LM Studio", "http://localhost:1234"),
        ProviderKind::Custom => ("Custom provider", ""),
    };
    Ok(Box::new(Compatible::new(name, default_url, config)?))
}

struct Anthropic;

impl Provider for Anthropic {
    fn model(&self) -> Model {
        Model::ClaudeOpus5_6
    }

    fn key_account(&self) -> String {
        "anthropic-api-key".into()
    }

    /// Key saved in the OS keyring wins; otherwise the SDK's environment lookup
    /// (`ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, or an `ant auth login` profile).
    fn client(&self) -> Result<Client, AiError> {
        match keys::load(&self.key_account())? {
            Some(key) => Client::new(key).map_err(|e| AiError::Api(e.to_string())),
            None => Client::from_env().map_err(|_| AiError::NoCredentials),
        }
    }

    fn structured_output(&self) -> bool {
        true
    }

    fn uses_environment(&self) -> bool {
        true
    }
}

struct Compatible {
    base_url: String,
    model: String,
}

impl Compatible {
    fn new(name: &str, default_url: &str, config: &ProviderConfig) -> Result<Self, AiError> {
        let url = match config.base_url.trim() {
            "" => default_url,
            url => url,
        };
        // The SDK appends `/v1/messages`, and OpenAI-style URLs often already end in `/v1`.
        let url = url.trim_end_matches('/');
        let url = url.strip_suffix("/v1").unwrap_or(url);
        if !reqwest::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https")) {
            return Err(AiError::Config(format!("{name} needs a base URL starting with http:// or https://")));
        }
        let model = config.model.trim();
        if model.is_empty() {
            return Err(AiError::Config(format!("{name} needs a model name")));
        }
        Ok(Self { base_url: url.to_string(), model: model.to_string() })
    }

    /// `Client::builder` reads no environment variables, so Anthropic credentials never reach this server.
    fn client_with_token(&self, token: Option<String>) -> Result<Client, AiError> {
        Client::builder()
            .base_url(&self.base_url)
            .auth_token(token.unwrap_or_else(|| PLACEHOLDER_TOKEN.into()))
            .timeout(COMPATIBLE_TIMEOUT)
            // Retrying a slow generation only queues more work on the same machine.
            .max_retries(0)
            .build()
            .map_err(|e| AiError::Config(e.to_string()))
    }
}

impl Provider for Compatible {
    fn model(&self) -> Model {
        Model::from(self.model.as_str())
    }

    fn key_account(&self) -> String {
        format!("compatible-api-key:{}", self.base_url)
    }

    fn client(&self) -> Result<Client, AiError> {
        self.client_with_token(keys::load(&self.key_account())?)
    }

    fn structured_output(&self) -> bool {
        false
    }

    fn uses_environment(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(kind: ProviderKind, base_url: &str, model: &str) -> ProviderConfig {
        ProviderConfig { kind, base_url: base_url.into(), model: model.into() }
    }

    #[test]
    fn factory_builds_each_kind() {
        let claude = create(&ProviderConfig::default()).unwrap();
        assert_eq!(claude.model(), Model::ClaudeOpus5_6);
        assert!(claude.structured_output() && claude.uses_environment());

        let ollama = create(&config(ProviderKind::Ollama, "", "qwen3")).unwrap();
        assert_eq!(ollama.key_account(), "compatible-api-key:http://localhost:11434");
        assert!(!ollama.structured_output() && !ollama.uses_environment());

        let lms = create(&config(ProviderKind::LmStudio, " http://10.0.0.2:1234/v1/ ", "m")).unwrap();
        assert_eq!(lms.key_account(), "compatible-api-key:http://10.0.0.2:1234");
    }

    #[test]
    fn factory_rejects_incomplete_settings() {
        for bad in [
            config(ProviderKind::Ollama, "", " "),
            config(ProviderKind::Custom, "", "m"),
            config(ProviderKind::Custom, "localhost:1234", "m"),
        ] {
            assert!(matches!(create(&bad), Err(AiError::Config(_))), "{bad:?}");
        }
    }

    #[test]
    fn settings_round_trip_and_default() {
        let path = std::env::temp_dir().join(format!("job-search-ai-{}.json", std::process::id()));
        assert_eq!(ProviderConfig::load(&path).unwrap(), ProviderConfig::default());
        let saved = config(ProviderKind::LmStudio, "", "google/gemma");
        saved.save(&path).unwrap();
        assert_eq!(ProviderConfig::load(&path).unwrap(), saved);
        std::fs::remove_file(&path).unwrap();
    }
}
