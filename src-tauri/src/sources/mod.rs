pub mod mcp;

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
    /// True when the page had no structured job data and only its title and description were used.
    pub partial: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("only http(s) URLs are supported")]
    BadUrl,
    #[error("request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("the site refused the request (HTTP {0}). It probably requires a login or blocks automated access; fill the form by hand")]
    Blocked(u16),
    #[error("{0}")]
    Mcp(String),
    #[error("{0}")]
    Failed(String),
    #[error("no job details found on that page (it may need a login or load its content with JavaScript); fill the form by hand")]
    NotFound,
}

impl Serialize for SourceError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

/// Where a job can be read from. The web source reads the public page; the MCP source asks a configured server.
#[allow(async_fn_in_trait)]
pub trait JobSource {
    async fn fetch(&self, url: &str) -> Result<JobData, SourceError>;
}

pub struct WebSource;

impl JobSource for WebSource {
    async fn fetch(&self, url: &str) -> Result<JobData, SourceError> {
        fetch_job(url).await
    }
}

/// The MCP server is only asked about LinkedIn links.
fn is_linkedin(url: &str) -> bool {
    reqwest::Url::parse(url.trim())
        .ok()
        .and_then(|u| u.host_str().map(|h| h == "linkedin.com" || h.ends_with(".linkedin.com")))
        .unwrap_or(false)
}

fn has_description(job: &JobData) -> bool {
    job.job_description.as_deref().is_some_and(|d| !d.trim().is_empty())
}

/// Read a job from the public page first. Only when that fails, or finds no description, and the link is a
/// LinkedIn one, ask the optional second source. Anything the second source lacks is filled from the page.
pub async fn import<W: JobSource, M: JobSource>(web: &W, second: Option<&M>, url: &str) -> Result<JobData, SourceError> {
    let first = web.fetch(url).await;
    if let Ok(job) = &first {
        if has_description(job) {
            return first;
        }
    }
    let Some(second) = second.filter(|_| is_linkedin(url)) else { return first };
    match (first, second.fetch(url).await) {
        (Ok(page), Ok(mut via)) => {
            if via.company.is_empty() { via.company = page.company; }
            if via.position.is_empty() { via.position = page.position; }
            via.partial = via.company.is_empty() || via.position.is_empty();
            Ok(via)
        }
        (Err(_), Ok(via)) => Ok(via),
        (Ok(page), Err(_)) => Ok(page), // the page had a title but no description; keep it and let the user paste one
        (Err(page_err), Err(mcp_err)) => Err(SourceError::Failed(format!("{page_err}. The LinkedIn MCP server also failed: {mcp_err}"))),
    }
}

/// Turn links copied from a browser into ones that serve the posting itself.
/// LinkedIn's search and collection pages show a job in a side panel and put its id in `currentJobId`;
/// the page for that job alone is `/jobs/view/<id>`.
pub fn normalize_url(url: &str) -> String {
    let url = url.trim();
    if let Ok(u) = reqwest::Url::parse(url) {
        let host = u.host_str().unwrap_or_default();
        if host == "linkedin.com" || host.ends_with(".linkedin.com") {
            if let Some((_, id)) = u.query_pairs().find(|(k, v)| k == "currentJobId" && v.chars().all(|c| c.is_ascii_digit())) {
                return format!("https://www.linkedin.com/jobs/view/{id}");
            }
        }
    }
    url.to_string()
}

/// Fetch a public job posting and read its structured data, falling back to the page's title and description.
pub async fn fetch_job(url: &str) -> Result<JobData, SourceError> {
    let url = normalize_url(url);
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(SourceError::BadUrl);
    }
    let resp = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(15))
        .build()?
        .get(&url)
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await?;
    let status = resp.status();
    if matches!(status.as_u16(), 401 | 403 | 429 | 999) {
        return Err(SourceError::Blocked(status.as_u16()));
    }
    let html = resp.error_for_status()?.text().await?;
    let mut job = parse_job_posting(&html, &url)
        .or_else(|| parse_page_metadata(&html, &url))
        .ok_or(SourceError::NotFound)?;
    enrich_description(&html, &mut job);
    Ok(job)
}

/// Headings that introduce the job description, in the languages we expect (compared case-insensitively).
const DESCRIPTION_HEADINGS: &[&str] = &[
    "sobre a vaga", "sobre o cargo", "descrição da vaga", "descrição do cargo", "descrição",
    "about the job", "about the role", "job description", "description", "about this role",
    "acerca de la oferta", "sobre el puesto", "descripción del puesto",
];

/// CSS selectors of containers that hold the whole description on common job pages (LinkedIn guest and logged-in).
const DESCRIPTION_SELECTORS: &[&str] = &[
    ".show-more-less-html__markup",
    ".description__text",
    "[data-testid=\"expandable-text-box\"]",
    "[data-testid=\"job-description\"]",
    "#job-description",
    "#jobDescriptionText",
    ".jobs-description__content",
    ".jobs-box__html-content",
];

/// Button and link captions that sit inside description containers and are not part of the posting.
const UI_LABELS: &[&str] = &[
    "show more", "show less", "see more", "see less", "ver mais", "ver menos", "mostrar mais", "mostrar menos",
    "mostrar más", "mostrar menos", "ver más",
];

/// Visible text of an element with block boundaries kept as line breaks and list items as "- " bullets.
fn element_text(html: &str) -> String {
    let marked = html
        .replace("<li>", "\n- <li>")
        .replace("<li ", "\n- <li ")
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("</p>", "\n")
        .replace("</div>", "\n")
        .replace("<button", "\n<button")
        .replace("</button>", "\n")
        .replace("</ul>", "\n")
        .replace("</ol>", "\n")
        .replace("</h1>", "\n").replace("</h2>", "\n").replace("</h3>", "\n").replace("</h4>", "\n");
    let frag = Html::parse_fragment(&marked);
    let text: String = frag.root_element().text().collect();
    let mut out: Vec<String> = Vec::new();
    for l in text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")) {
        if UI_LABELS.contains(&l.to_lowercase().as_str()) {
            continue;
        }
        if l.is_empty() {
            if out.last().is_some_and(|p| !p.is_empty()) {
                out.push(String::new());
            }
        } else {
            out.push(l);
        }
    }
    out.join("\n").trim().to_string()
}

/// Find the full description in the page body. Returns the longest candidate found by selector or by heading.
pub fn extract_description(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    let mut best: Option<String> = None;
    let mut consider = |text: String| {
        if text.chars().count() >= 80 && best.as_ref().map_or(true, |b| text.chars().count() > b.chars().count()) {
            best = Some(text);
        }
    };

    for sel in DESCRIPTION_SELECTORS {
        if let Ok(s) = Selector::parse(sel) {
            for el in doc.select(&s) {
                consider(element_text(&el.html()));
            }
        }
    }

    // A heading such as "Sobre a vaga": the description is what follows it in the same container.
    if let Ok(s) = Selector::parse("h1, h2, h3, h4, h5, strong, span, p, div") {
        for el in doc.select(&s) {
            let own: String = el.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
            if own.len() > 40 || !DESCRIPTION_HEADINGS.contains(&own.trim_end_matches(':')) {
                continue;
            }
            // Walk up to the nearest ancestor that holds more than the heading, and keep what comes after it.
            let mut node = el.parent();
            while let Some(n) = node {
                if let Some(parent) = scraper::ElementRef::wrap(n) {
                    let full = element_text(&parent.html());
                    let after = full
                        .to_lowercase()
                        .find(&own)
                        .map(|i| full[i + own.len()..].trim_start_matches(':').trim().to_string());
                    if let Some(after) = after {
                        if after.chars().count() >= 80 {
                            consider(after);
                            break;
                        }
                    }
                }
                node = n.parent();
            }
        }
    }
    best
}

/// Prefer the page's full description over a missing or shorter one (a title-tag summary, a truncated snippet).
pub fn enrich_description(html: &str, job: &mut JobData) {
    if let Some(full) = extract_description(html) {
        let current = job.job_description.as_deref().map_or(0, |d| d.chars().count());
        if full.chars().count() > current {
            job.job_description = Some(full);
        }
    }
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
        partial: false,
    }
}

fn meta(doc: &Html, key: &str) -> Option<String> {
    let sel = Selector::parse(&format!(r#"meta[property="{key}"], meta[name="{key}"]"#)).ok()?;
    doc.select(&sel).find_map(|e| e.value().attr("content")).map(str::trim).filter(|v| !v.is_empty()).map(String::from)
}

/// Last resort: the page's Open Graph tags or `<title>`. Gives a position and company to edit, not a full posting.
pub fn parse_page_metadata(html: &str, url: &str) -> Option<JobData> {
    let doc = Html::parse_document(html);
    let title = meta(&doc, "og:title").or_else(|| {
        let sel = Selector::parse("title").ok()?;
        doc.select(&sel).next().map(|e| e.text().collect::<String>().trim().to_string()).filter(|t| !t.is_empty())
    })?;
    let site = meta(&doc, "og:site_name");

    // "Acme hiring Rust Engineer in Lisbon | LinkedIn"
    let mut head = title.rsplit_once(" | ").map(|(h, _)| h).unwrap_or(&title).trim().to_string();
    let (mut company, mut position, mut location) = (String::new(), String::new(), None);
    if let Some((c, rest)) = head.split_once(" hiring ") {
        company = c.trim().to_string();
        match rest.rsplit_once(" in ") {
            Some((p, l)) => {
                position = p.trim().to_string();
                location = Some(l.trim().to_string());
            }
            None => position = rest.trim().to_string(),
        }
    } else {
        // "Rust Engineer - Acme" / "Rust Engineer at Acme"
        for sep in [" at ", " - ", " – "] {
            if let Some((p, c)) = head.split_once(sep) {
                position = p.trim().to_string();
                company = c.trim().to_string();
                break;
            }
        }
        if position.is_empty() {
            position = std::mem::take(&mut head);
        }
    }
    if company.is_empty() {
        company = site.filter(|s| s != "LinkedIn").unwrap_or_default();
    }
    Some(JobData {
        company,
        position,
        url: url.to_string(),
        location,
        salary: None,
        job_description: meta(&doc, "og:description").or_else(|| meta(&doc, "description")),
        partial: true,
    })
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
    fn linkedin_search_links_become_job_links() {
        assert_eq!(
            normalize_url("https://www.linkedin.com/jobs/search/?currentJobId=4123456789&keywords=rust"),
            "https://www.linkedin.com/jobs/view/4123456789"
        );
        assert_eq!(
            normalize_url("https://br.linkedin.com/jobs/collections/recommended/?currentJobId=42"),
            "https://www.linkedin.com/jobs/view/42"
        );
        assert_eq!(normalize_url("  https://example.com/job/1 "), "https://example.com/job/1");
        assert_eq!(normalize_url("https://notlinkedin.com/?currentJobId=1"), "https://notlinkedin.com/?currentJobId=1");
        assert_eq!(normalize_url("https://www.linkedin.com/jobs/search/?currentJobId=abc"), "https://www.linkedin.com/jobs/search/?currentJobId=abc");
    }

    #[test]
    fn falls_back_to_linkedin_style_titles() {
        let html = r#"<head><meta property="og:title" content="Acme hiring Senior Rust Engineer in Lisbon, Portugal | LinkedIn">
            <meta property="og:description" content="Build fast systems."></head>"#;
        let j = parse_page_metadata(html, "u").unwrap();
        assert_eq!((j.company.as_str(), j.position.as_str()), ("Acme", "Senior Rust Engineer"));
        assert_eq!(j.location.as_deref(), Some("Lisbon, Portugal"));
        assert_eq!(j.job_description.as_deref(), Some("Build fast systems."));
        assert!(j.partial);
    }

    #[test]
    fn falls_back_to_generic_titles() {
        let j = parse_page_metadata("<title>Rust Engineer at Globex</title>", "u").unwrap();
        assert_eq!((j.company.as_str(), j.position.as_str()), ("Globex", "Rust Engineer"));
        let j = parse_page_metadata("<title>Careers</title>", "u").unwrap();
        assert_eq!(j.position, "Careers");
        assert!(parse_page_metadata("<html></html>", "u").is_none());
    }

    const SOBRE: &str = "Estamos buscando uma pessoa engenheira de software para construir serviços em Rust e Kubernetes, \
trabalhando com times de produto em projetos de longo prazo.";

    #[test]
    fn extracts_description_by_known_container() {
        let html = format!(
            r#"<section><div class="show-more-less-html__markup"><p>{SOBRE}</p><ul><li>Rust</li><li>Docker</li></ul></div></section>"#
        );
        let d = extract_description(&html).unwrap();
        assert!(d.starts_with("Estamos buscando"), "{d}");
        assert!(d.contains("- Rust\n- Docker"), "{d}");
    }

    #[test]
    fn drops_show_more_buttons() {
        let html = format!(
            r#"<div class="description__text description__text--rich"><section><div>{SOBRE}</div>
               <button>Show more</button><button>Show less</button><button>Ver mais</button></section></div>"#
        );
        let d = extract_description(&html).unwrap();
        assert!(d.ends_with("longo prazo."), "{d:?}");
    }

    #[test]
    fn extracts_description_after_sobre_a_vaga_heading() {
        let html = format!(
            r#"<main><div class="top"><h1>Engenheiro Rust</h1></div>
               <div class="card"><h2>Sobre a vaga</h2><div><p>{SOBRE}</p><p>Requisitos: Rust, SQL.</p></div></div>
               <div class="other"><h2>Mais vagas</h2><p>curta</p></div></main>"#
        );
        let d = extract_description(&html).unwrap();
        assert!(d.starts_with("Estamos buscando"), "{d}");
        assert!(d.contains("Requisitos: Rust, SQL."), "{d}");
        assert!(!d.to_lowercase().contains("sobre a vaga") && !d.contains("Mais vagas"), "{d}");
    }

    #[test]
    fn english_heading_and_short_sections_are_ignored() {
        let html = format!(r#"<div><h3>About the job</h3><p>{SOBRE}</p></div><div><h3>Description</h3><p>too short</p></div>"#);
        assert!(extract_description(&html).unwrap().starts_with("Estamos buscando"));
        assert!(extract_description("<div><h3>About the job</h3><p>short</p></div>").is_none());
    }

    #[test]
    fn enrich_replaces_a_truncated_description_but_keeps_a_longer_one() {
        let html = format!(r#"<div class="description__text"><p>{SOBRE}</p></div>"#);
        let mut job = JobData { job_description: Some("Estamos buscando uma pessoa…".into()), partial: true, ..Default::default() };
        enrich_description(&html, &mut job);
        assert!(job.job_description.as_deref().unwrap().contains("longo prazo"));

        let long = "x ".repeat(500);
        let mut job = JobData { job_description: Some(long.clone()), ..Default::default() };
        enrich_description(&html, &mut job);
        assert_eq!(job.job_description.as_deref(), Some(long.as_str()));
    }

    struct Fake(Result<JobData, String>);
    impl JobSource for Fake {
        async fn fetch(&self, _: &str) -> Result<JobData, SourceError> {
            self.0.clone().map_err(SourceError::Mcp)
        }
    }

    fn job(company: &str, position: &str, desc: Option<&str>) -> JobData {
        JobData { company: company.into(), position: position.into(), job_description: desc.map(String::from), ..Default::default() }
    }

    const LI: &str = "https://www.linkedin.com/jobs/view/4504060461/";

    #[tokio::test(flavor = "current_thread")]
    async fn a_complete_page_never_calls_the_second_source() {
        let web = Fake(Ok(job("A", "B", Some("full text"))));
        let mcp = Fake(Err("must not be called".into()));
        assert_eq!(import(&web, Some(&mcp), LI).await.unwrap().company, "A");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_second_source_fills_in_a_missing_description_and_keeps_page_fields() {
        let web = Fake(Ok(job("PageCo", "PageTitle", None)));
        let mcp = Fake(Ok(job("", "", Some("from mcp"))));
        let j = import(&web, Some(&mcp), LI).await.unwrap();
        assert_eq!((j.company.as_str(), j.position.as_str()), ("PageCo", "PageTitle"));
        assert_eq!(j.job_description.as_deref(), Some("from mcp"));
        assert!(!j.partial);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_second_source_rescues_a_blocked_page() {
        let web = Fake(Err("blocked".into()));
        let mcp = Fake(Ok(job("C", "P", Some("d"))));
        assert_eq!(import(&web, Some(&mcp), LI).await.unwrap().position, "P");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn non_linkedin_links_and_disabled_sources_use_only_the_page() {
        let web = Fake(Err("blocked".into()));
        let mcp = Fake(Ok(job("C", "P", Some("d"))));
        assert!(import(&web, Some(&mcp), "https://example.com/job/1").await.is_err());
        assert!(import::<_, Fake>(&web, None, LI).await.is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn when_both_fail_the_error_says_so_and_a_failed_second_source_keeps_the_page_result() {
        let both = import(&Fake(Err("page down".into())), Some(&Fake(Err("no login".into()))), LI).await.unwrap_err().to_string();
        assert!(both.contains("page down") && both.contains("no login"), "{both}");
        let kept = import(&Fake(Ok(job("A", "B", None))), Some(&Fake(Err("no login".into()))), LI).await.unwrap();
        assert_eq!(kept.position, "B");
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


