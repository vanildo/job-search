//! Suggested resume edits: vetting, honesty warnings, and applying accepted ones.
use super::ats;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Suggestion {
    /// Text copied verbatim from the resume, long enough to appear exactly once.
    pub original: String,
    /// The reworded text. It may only restate facts already present in the resume.
    pub replacement: String,
    /// One sentence on why this edit helps for this job.
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct Suggestions {
    /// Small, independent edits.
    pub changes: Vec<Suggestion>,
    /// Job keywords the resume gives no evidence for. These are gaps to address honestly, not to claim.
    pub unsupported_keywords: Vec<String>,
}

/// A suggestion that passed vetting, with the warnings the user should read before accepting it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Change {
    pub id: usize,
    #[serde(flatten)]
    pub suggestion: Suggestion,
    pub warnings: Vec<String>,
}

/// Drop suggestions that can't be applied, and flag ones that add claims the resume doesn't make.
pub fn vet(resume: &str, jd: &str, raw: Vec<Suggestion>) -> Vec<Change> {
    let resume_tokens: HashSet<String> = ats::tokenize(resume).into_iter().collect();
    let jd_keywords: HashSet<String> = ats::extract_keywords(jd)
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| !k.contains(' '))
        .collect();

    let mut out = Vec::new();
    for s in raw {
        let (orig, repl) = (s.original.trim(), s.replacement.trim());
        if orig.is_empty() || repl.is_empty() || orig == repl || resume.matches(orig).count() != 1 {
            continue;
        }
        let orig_tokens: HashSet<String> = ats::tokenize(orig).into_iter().collect();
        let mut warnings = Vec::new();

        let mut figures: Vec<String> = ats::tokenize(repl)
            .into_iter()
            .filter(|t| t.chars().any(|c| c.is_ascii_digit()) && !orig_tokens.contains(t) && !resume_tokens.contains(t))
            .collect();
        figures.dedup();
        if !figures.is_empty() {
            warnings.push(format!("Introduces figures not in your resume: {}", figures.join(", ")));
        }

        let mut added: Vec<String> = ats::tokenize(repl)
            .into_iter()
            .filter(|t| jd_keywords.contains(t) && !resume_tokens.contains(t))
            .collect();
        added.sort();
        added.dedup();
        if !added.is_empty() {
            warnings.push(format!(
                "Adds {} which your resume never mentions. Keep only if it is true",
                added.join(", ")
            ));
        }

        out.push(Change {
            id: out.len(),
            suggestion: Suggestion { original: orig.to_string(), replacement: repl.to_string(), reason: s.reason },
            warnings,
        });
    }
    out
}

/// Apply accepted suggestions in order. Returns the new text and the indexes that were skipped
/// because their original text no longer appears exactly once (for example after an overlapping edit).
pub fn apply(resume: &str, accepted: &[Suggestion]) -> (String, Vec<usize>) {
    let mut text = resume.to_string();
    let mut skipped = Vec::new();
    for (i, s) in accepted.iter().enumerate() {
        if !s.original.is_empty() && text.matches(s.original.as_str()).count() == 1 {
            text = text.replacen(s.original.as_str(), &s.replacement, 1);
        } else {
            skipped.push(i);
        }
    }
    (text, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESUME: &str = "## Experience\nBuilt backend services in Python and Java.\nLed a team of 4 engineers.\n";
    const JD: &str = "We need Rust and Kubernetes experience. Rust services, Kubernetes deploys.";

    fn s(o: &str, r: &str) -> Suggestion {
        Suggestion { original: o.into(), replacement: r.into(), reason: "x".into() }
    }

    #[test]
    fn drops_unappliable_suggestions() {
        let v = vet(RESUME, JD, vec![
            s("not in resume", "x"),
            s("Python", "Python"),
            s("", "x"),
            s("Built backend services", "Designed backend services"),
        ]);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].id, 0);
    }

    #[test]
    fn drops_ambiguous_originals() {
        assert!(vet("a b a", JD, vec![s("a", "c")]).is_empty());
    }

    #[test]
    fn warns_when_a_job_keyword_the_resume_lacks_is_added() {
        let v = vet(RESUME, JD, vec![s("Built backend services in Python", "Built Rust backend services in Python")]);
        assert!(v[0].warnings.iter().any(|w| w.contains("rust")), "{:?}", v[0].warnings);
    }

    #[test]
    fn no_warning_for_plain_rewording() {
        let v = vet(RESUME, JD, vec![s("Built backend services", "Developed backend services")]);
        assert!(v[0].warnings.is_empty(), "{:?}", v[0].warnings);
    }

    #[test]
    fn warns_on_new_figures() {
        let v = vet(RESUME, JD, vec![s("Led a team of 4 engineers.", "Led a team of 12 engineers.")]);
        assert!(v[0].warnings.iter().any(|w| w.contains("12")));
    }

    #[test]
    fn apply_in_order_and_skip_conflicts() {
        let (text, skipped) = apply(RESUME, &[
            s("Built backend services", "Developed backend services"),
            s("Built backend services", "again"), // original is gone now
        ]);
        assert!(text.contains("Developed backend services in Python"));
        assert_eq!(skipped, vec![1]);
    }
}
