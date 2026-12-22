//! CSV export of the tracker.
use crate::db::Application;

/// Quote a field when needed. Cells that start with a formula character get a leading apostrophe so
/// spreadsheets show them as text instead of evaluating them.
fn cell(value: &str) -> String {
    let mut v = value.to_string();
    if v.starts_with(['=', '+', '-', '@']) {
        v.insert(0, '\'');
    }
    if v.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

pub fn applications_csv(apps: &[Application]) -> String {
    let mut out = String::from(
        "id,company,position,status,source,url,location,salary,applied_at,created_at,updated_at,notes,job_description\n",
    );
    for a in apps {
        let row = [
            a.id.to_string(),
            a.company.clone(),
            a.position.clone(),
            a.status.clone(),
            a.source.clone(),
            a.url.clone().unwrap_or_default(),
            a.location.clone().unwrap_or_default(),
            a.salary.clone().unwrap_or_default(),
            a.applied_at.clone().unwrap_or_default(),
            a.created_at.clone(),
            a.updated_at.clone(),
            a.notes.clone().unwrap_or_default(),
            a.job_description.clone().unwrap_or_default(),
        ];
        out.push_str(&row.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> Application {
        Application {
            id: 7,
            company: "Acme, Inc.".into(),
            position: "Dev \"Rust\"".into(),
            url: Some("https://x.test/1".into()),
            source: "manual".into(),
            status: "Applied".into(),
            salary: Some("-".into()),
            location: None,
            notes: Some("line one\nline two".into()),
            job_description: Some("=HYPERLINK(\"http://evil\")".into()),
            applied_at: Some("2026-12-02T10:00:00Z".into()),
            created_at: "2026-12-01T10:00:00Z".into(),
            updated_at: "2026-12-02T10:00:00Z".into(),
        }
    }

    #[test]
    fn quotes_escapes_and_neutralises_formulas() {
        let csv = applications_csv(&[app()]);
        let mut lines = csv.splitn(2, '\n');
        assert!(lines.next().unwrap().starts_with("id,company,position"));
        let row = lines.next().unwrap();
        assert!(row.starts_with("7,\"Acme, Inc.\",\"Dev \"\"Rust\"\"\",Applied,manual,https://x.test/1,,'-,"), "{row}");
        assert!(row.contains("\"line one\nline two\""), "{row}");
        assert!(row.contains("\"'=HYPERLINK(\"\"http://evil\"\")\""), "{row}");
    }

    #[test]
    fn header_only_when_empty() {
        assert_eq!(applications_csv(&[]).lines().count(), 1);
    }
}
