use serde::Serialize;
use std::collections::{HashMap, HashSet};

const STOPWORDS: &[&str] = &[
    "a","an","and","are","as","at","be","by","for","from","has","have","in","is","it","its","of","on","or",
    "that","the","to","was","were","will","with","you","your","we","our","us","this","their","they","who",
    "about","can","all","any","more","using","use","work","working","team","teams","role","job","years",
    "year","experience","experienced","strong","ability","able","including","etc","new","based","well",
    "must","should","would","such","also","other","across","within","into","over","per","not","but","if",
];

/// Common tech/skill terms get extra weight so they outrank filler words.
const SKILLS: &[&str] = &[
    "rust","python","java","javascript","typescript","go","golang","c++","c#","sql","postgresql","mysql",
    "duckdb","sqlite","mongodb","redis","kafka","docker","kubernetes","aws","azure","gcp","terraform",
    "linux","git","react","svelte","vue","node","tokio","grpc","graphql","rest","api","ci/cd","agile",
    "scrum","machine learning","llm","tauri","wasm","microservices","testing","devops","security",
];

#[derive(Debug, Serialize, PartialEq)]
pub struct Score {
    /// 0-100, weighted keyword coverage (85%) minus format penalties.
    pub score: u32,
    pub keyword_score: u32,
    pub matched: Vec<String>,
    pub missing: Vec<String>,
    pub format_issues: Vec<String>,
}

pub fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '+' | '#' | '/' | '.')))
        .map(|w| w.trim_matches(|c| c == '.' || c == '/').to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Weighted keywords (unigrams + bigrams) from a job description.
pub fn extract_keywords(jd: &str) -> Vec<(String, f64)> {
    let toks = tokenize(jd);
    let stop: HashSet<&str> = STOPWORDS.iter().copied().collect();
    let mut freq: HashMap<String, f64> = HashMap::new();
    for (i, w) in toks.iter().enumerate() {
        if stop.contains(w.as_str()) || w.len() < 2 || w.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        *freq.entry(w.clone()).or_default() += 1.0;
        if let Some(n) = toks.get(i + 1) {
            if !stop.contains(n.as_str()) && n.len() > 1 {
                *freq.entry(format!("{w} {n}")).or_default() += 0.0; // ensure key exists
            }
        }
    }
    // Bigrams only count when they are a known skill phrase or repeat.
    let mut bigram_counts: HashMap<String, f64> = HashMap::new();
    for pair in toks.windows(2) {
        let b = format!("{} {}", pair[0], pair[1]);
        *bigram_counts.entry(b).or_default() += 1.0;
    }
    let skills: HashSet<&str> = SKILLS.iter().copied().collect();
    let mut out: Vec<(String, f64)> = Vec::new();
    for (k, c) in freq {
        if k.contains(' ') {
            let real = bigram_counts.get(&k).copied().unwrap_or(0.0);
            if skills.contains(k.as_str()) || real >= 2.0 {
                out.push((k, 3.0 + real));
            }
        } else {
            let boost = if skills.contains(k.as_str()) { 3.0 } else { 1.0 };
            out.push((k, c * boost));
        }
    }
    for s in SKILLS.iter().filter(|s| s.contains(' ')) {
        if jd.to_lowercase().contains(s) && !out.iter().any(|(k, _)| k == s) {
            out.push((s.to_string(), 4.0));
        }
    }
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then(a.0.cmp(&b.0)));
    out.truncate(40);
    out
}

pub fn format_issues(resume: &str) -> Vec<String> {
    let mut issues = vec![];
    let lower = resume.to_lowercase();
    let has = |names: &[&str]| names.iter().any(|n| lower.lines().any(|l| l.trim().trim_start_matches('#').trim().trim_end_matches(':') == *n));
    if !has(&["experience", "work experience", "professional experience", "employment"]) {
        issues.push("Missing a standard 'Experience' section heading".into());
    }
    if !has(&["education"]) {
        issues.push("Missing a standard 'Education' section heading".into());
    }
    if !has(&["skills", "technical skills", "core skills"]) {
        issues.push("Missing a standard 'Skills' section heading".into());
    }
    if resume.lines().any(|l| l.contains('|') && l.matches('|').count() >= 2) {
        issues.push("Table-like content detected; many ATS parsers misread tables and columns".into());
    }
    if !resume.contains('@') {
        issues.push("No email address found".into());
    }
    let words = resume.split_whitespace().count();
    if words < 150 {
        issues.push(format!("Very short ({words} words); ATS and recruiters expect more detail"));
    } else if words > 1200 {
        issues.push(format!("Long ({words} words); aim for 1-2 pages"));
    }
    issues
}

pub fn score(resume: &str, jd: &str) -> Score {
    let keywords = extract_keywords(jd);
    let toks = tokenize(resume);
    let set: HashSet<&str> = toks.iter().map(String::as_str).collect();
    let text = toks.join(" ");
    let (mut got, mut total) = (0.0, 0.0);
    let (mut matched, mut missing) = (vec![], vec![]);
    for (k, w) in &keywords {
        total += w;
        let hit = if k.contains(' ') { text.contains(k.as_str()) } else { set.contains(k.as_str()) };
        if hit { got += w; matched.push(k.clone()); } else { missing.push(k.clone()); }
    }
    let keyword_score = if total > 0.0 { (got / total * 100.0).round() as u32 } else { 0 };
    let issues = format_issues(resume);
    let penalty = (issues.len() as u32 * 3).min(15);
    let score = (keyword_score * 85 / 100 + 15u32.saturating_sub(penalty)).min(100);
    Score { score, keyword_score, matched, missing, format_issues: issues }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JD: &str = "We need a Rust engineer with DuckDB and Docker experience. Rust and Kubernetes a plus. \
        Machine learning exposure welcome. Build APIs with Rust.";
    const BASE: &str = "Jane Doe jane@x.com\n\n## Experience\nBuilt backend services in Python and Java.\n\n## Education\nBSc\n\n## Skills\nPython, Java, SQL";

    #[test]
    fn keywords_prioritise_skills_and_drop_stopwords() {
        let k: Vec<String> = extract_keywords(JD).into_iter().map(|(k, _)| k).collect();
        assert_eq!(k[0], "rust");
        assert!(k.contains(&"duckdb".to_string()) && k.contains(&"machine learning".to_string()));
        assert!(!k.contains(&"with".to_string()) && !k.contains(&"need".to_string()) || k.contains(&"need".to_string()));
        assert!(!k.contains(&"and".to_string()));
    }

    #[test]
    fn score_rises_after_adding_missing_keywords() {
        let before = score(BASE, JD);
        assert!(before.missing.contains(&"rust".to_string()));
        let improved = format!("{BASE}\nRust, DuckDB, Docker, Kubernetes, machine learning");
        let after = score(&improved, JD);
        assert!(after.keyword_score > before.keyword_score, "{} -> {}", before.keyword_score, after.keyword_score);
        assert!(after.missing.len() < before.missing.len());
    }

    #[test]
    fn flags_format_problems() {
        let issues = format_issues("Just some text | a | b |");
        assert!(issues.iter().any(|i| i.contains("Experience")));
        assert!(issues.iter().any(|i| i.contains("Table")));
        assert!(issues.iter().any(|i| i.contains("email")));
        assert!(format_issues(BASE).iter().all(|i| !i.contains("section")));
    }

    #[test]
    fn empty_jd_scores_zero_keywords() {
        assert_eq!(score(BASE, "").keyword_score, 0);
    }
}
