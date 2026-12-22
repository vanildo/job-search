use scraper::{Html, Selector};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct JobData {
    pub company: String,
    pub position: String,
    pub url: String,
    pub location: Option<String>,
    pub salary: Option<String>,
    pub job_description: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("only http(s) URLs are supported")]
    BadUrl,
    #[error("request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("no JobPosting data found on that page (try adding it manually)")]
    NotFound,
}

impl Serialize for SourceError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

/// Fetch a public job posting and parse its schema.org JSON-LD.
pub async fn fetch_job(url: &str) -> Result<JobData, SourceError> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(SourceError::BadUrl);
    }
    let html = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) job-tracker/0.1")
        .timeout(std::time::Duration::from_secs(15))
        .build()?
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_job_posting(&html, url).ok_or(SourceError::NotFound)
}

pub fn parse_job_posting(html: &str, url: &str) -> Option<JobData> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse(r#"script[type="application/ld+json"]"#).ok()?;
    for el in doc.select(&sel) {
        let text: String = el.text().collect();
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        if let Some(job) = find_posting(&v) {
            return Some(to_job_data(job, url));
        }
    }
    None
}

fn find_posting(v: &Value) -> Option<&Value> {
    match v {
        Value::Array(a) => a.iter().find_map(find_posting),
        Value::Object(o) => {
            if is_posting(o.get("@type")) {
                return Some(v);
            }
            o.get("@graph").and_then(find_posting)
        }
        _ => None,
    }
}

fn is_posting(t: Option<&Value>) -> bool {
    match t {
        Some(Value::String(s)) => s == "JobPosting",
        Some(Value::Array(a)) => a.iter().any(|x| x == "JobPosting"),
        _ => false,
    }
}

fn s(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|x| !x.is_empty()).map(String::from)
}

fn to_job_data(j: &Value, url: &str) -> JobData {
    let location = j.get("jobLocation").and_then(|l| {
        let l = if l.is_array() { l.get(0)? } else { l };
        let a = l.get("address")?;
        let parts: Vec<String> = ["addressLocality", "addressRegion", "addressCountry"]
            .iter()
            .filter_map(|k| a.get(*k).and_then(|x| x.as_str().map(String::from)))
            .collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    });
    let salary = j.get("baseSalary").and_then(|b| {
        let cur = b.get("currency").and_then(s).unwrap_or_default();
        let val = b.get("value")?;
        let num = |k: &str| val.get(k).and_then(Value::as_f64);
        let unit = val.get("unitText").and_then(s).unwrap_or_default().to_lowercase();
        let amt = match (num("minValue"), num("maxValue"), num("value")) {
            (Some(a), Some(b), _) => format!("{a:.0}-{b:.0}"),
            (_, _, Some(v)) => format!("{v:.0}"),
            _ => return None,
        };
        Some(format!("{cur} {amt} {unit}").trim().to_string())
    });
    JobData {
        company: j.get("hiringOrganization").and_then(|o| o.get("name")).and_then(s).unwrap_or_default(),
        position: j.get("title").and_then(s).unwrap_or_default(),
        url: url.to_string(),
        location,
        salary,
        job_description: j.get("description").and_then(s).map(|d| html_to_text(&d)),
    }
}

fn html_to_text(html: &str) -> String {
    // Some sites entity-escape the markup inside JSON-LD; decode it first.
    let decoded;
    let html = if html.contains("&lt;") {
        decoded = Html::parse_fragment(html).root_element().text().collect::<String>();
        decoded.as_str()
    } else {
        html
    };
    let frag = Html::parse_fragment(&html.replace("</li>", "\n").replace("</p>", "\n").replace("<br>", "\n"));
    let text: String = frag.root_element().text().collect();
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fixture() {
        let html = include_str!("../../tests/fixtures/job.html");
        let j = parse_job_posting(html, "https://x.test/1").unwrap();
        assert_eq!(j.position, "Senior Rust Engineer");
        assert_eq!(j.company, "Acme Corp");
        assert_eq!(j.location.as_deref(), Some("Lisbon, PT"));
        assert_eq!(j.salary.as_deref(), Some("EUR 60000-80000 year"));
        let d = j.job_description.unwrap();
        assert!(d.contains("Build fast systems.") && d.contains("Rust\nDuckDB"), "{d}");
    }

    #[test]
    fn finds_posting_in_graph() {
        let html = r#"<script type="application/ld+json">{"@graph":[{"@type":"WebSite"},{"@type":"JobPosting","title":"X","hiringOrganization":{"name":"Y"}}]}</script>"#;
        assert_eq!(parse_job_posting(html, "u").unwrap().company, "Y");
    }

    #[test]
    fn none_without_posting() {
        assert!(parse_job_posting("<html></html>", "u").is_none());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn rejects_non_http() {
        assert!(matches!(fetch_job("file:///etc/passwd").await, Err(SourceError::BadUrl)));
    }
}
