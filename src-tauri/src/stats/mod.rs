//! Dashboard numbers. Pure functions over applications and their status history, so they behave the same
//! on every database backend and are easy to test.
use crate::db::{Application, StatusChange, STATUSES};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use serde::Serialize;
use std::collections::HashMap;

/// Stages of the main pipeline, in order. Rejected, Withdrawn and Ghosted are outcomes, not stages.
const PIPELINE: [&str; 5] = ["Saved", "Applied", "Screening", "Interview", "Offer"];
const WEEKS: usize = 8;

#[derive(Debug, Serialize, PartialEq)]
pub struct FunnelStep {
    pub stage: String,
    /// Applications that reached this stage or a later one (a card dragged straight to Interview counts for Screening too).
    pub reached: usize,
    /// Share of the previous stage, in percent. `None` for the first stage or when the previous one is empty.
    pub pct_of_previous: Option<f64>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct SourceStat {
    pub source: String,
    pub total: usize,
    pub applied: usize,
    pub responded: usize,
    /// `responded / applied` in percent, `None` until something was applied.
    pub response_rate: Option<f64>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct StageTime {
    pub status: String,
    pub avg_days: f64,
    pub samples: usize,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct WeekCount {
    /// Monday of the week, `YYYY-MM-DD` (UTC).
    pub week_start: String,
    pub applied: usize,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Stats {
    pub total: usize,
    pub by_status: Vec<(String, usize)>,
    pub funnel: Vec<FunnelStep>,
    pub applied: usize,
    pub responded: usize,
    pub response_rate: Option<f64>,
    pub by_source: Vec<SourceStat>,
    pub avg_days_in_stage: Vec<StageTime>,
    pub weekly: Vec<WeekCount>,
    pub weekly_goal: u32,
    pub applied_this_week: usize,
}

fn parse(ts: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(ts).ok().map(|d| d.with_timezone(&Utc))
}

fn pct(part: usize, whole: usize) -> Option<f64> {
    (whole > 0).then(|| (part as f64 / whole as f64 * 1000.0).round() / 10.0)
}

fn monday(d: DateTime<Utc>) -> NaiveDate {
    let day = d.date_naive();
    day - Duration::days(day.weekday().num_days_from_monday() as i64)
}

pub fn compute(apps: &[Application], history: &[(i64, StatusChange)], now: DateTime<Utc>, weekly_goal: u32) -> Stats {
    let mut by_app: HashMap<i64, Vec<&StatusChange>> = HashMap::new();
    for (id, change) in history {
        by_app.entry(*id).or_default().push(change);
    }

    // Per application: highest pipeline stage reached, whether it was applied to, and whether anyone answered.
    let mut reached = [0usize; PIPELINE.len()];
    let mut applied_total = 0;
    let mut responded_total = 0;
    let mut sources: HashMap<&str, (usize, usize, usize)> = HashMap::new();

    for a in apps {
        let mut seen: Vec<&str> = by_app.get(&a.id).map(|h| h.iter().map(|c| c.status.as_str()).collect()).unwrap_or_default();
        seen.push(a.status.as_str());
        let top = seen.iter().filter_map(|s| PIPELINE.iter().position(|p| p == s)).max().unwrap_or(0);
        for slot in reached.iter_mut().take(top + 1) {
            *slot += 1;
        }
        let applied = top >= 1 || a.applied_at.is_some();
        let responded = applied && (top >= 2 || seen.contains(&"Rejected"));
        if applied {
            applied_total += 1;
        }
        if responded {
            responded_total += 1;
        }
        let entry = sources.entry(a.source.as_str()).or_default();
        entry.0 += 1;
        entry.1 += applied as usize;
        entry.2 += responded as usize;
    }

    let funnel = PIPELINE
        .iter()
        .enumerate()
        .map(|(i, stage)| FunnelStep {
            stage: stage.to_string(),
            reached: reached[i],
            pct_of_previous: if i == 0 { None } else { pct(reached[i], reached[i - 1]) },
        })
        .collect();

    let mut by_source: Vec<SourceStat> = sources
        .into_iter()
        .map(|(source, (total, applied, responded))| SourceStat {
            source: source.to_string(),
            total,
            applied,
            responded,
            response_rate: pct(responded, applied),
        })
        .collect();
    by_source.sort_by(|a, b| b.total.cmp(&a.total).then(a.source.cmp(&b.source)));

    // Time spent in a stage = gap to the next change. The stage an application is still in has no end yet.
    let mut durations: HashMap<&str, (f64, usize)> = HashMap::new();
    for changes in by_app.values() {
        for pair in changes.windows(2) {
            if let (Some(from), Some(to)) = (parse(&pair[0].changed_at), parse(&pair[1].changed_at)) {
                let days = (to - from).num_seconds() as f64 / 86_400.0;
                if days >= 0.0 {
                    let e = durations.entry(pair[0].status.as_str()).or_default();
                    e.0 += days;
                    e.1 += 1;
                }
            }
        }
    }
    let avg_days_in_stage = STATUSES
        .iter()
        .filter_map(|s| {
            durations.get(s).map(|(sum, n)| StageTime {
                status: s.to_string(),
                avg_days: (sum / *n as f64 * 10.0).round() / 10.0,
                samples: *n,
            })
        })
        .collect();

    let this_monday = monday(now);
    let mut weekly: Vec<WeekCount> = (0..WEEKS)
        .rev()
        .map(|i| WeekCount { week_start: (this_monday - Duration::weeks(i as i64)).to_string(), applied: 0 })
        .collect();
    for a in apps {
        if let Some(when) = a.applied_at.as_deref().and_then(parse) {
            let week = monday(when).to_string();
            if let Some(w) = weekly.iter_mut().find(|w| w.week_start == week) {
                w.applied += 1;
            }
        }
    }
    let applied_this_week = weekly.last().map_or(0, |w| w.applied);

    Stats {
        total: apps.len(),
        by_status: STATUSES
            .iter()
            .map(|s| (s.to_string(), apps.iter().filter(|a| a.status == *s).count()))
            .collect(),
        funnel,
        applied: applied_total,
        responded: responded_total,
        response_rate: pct(responded_total, applied_total),
        by_source,
        avg_days_in_stage,
        weekly,
        weekly_goal,
        applied_this_week,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: i64, source: &str, status: &str, applied_at: Option<&str>) -> Application {
        Application {
            id,
            company: format!("Co{id}"),
            position: "Dev".into(),
            url: None,
            source: source.into(),
            status: status.into(),
            salary: None,
            location: None,
            notes: None,
            job_description: None,
            applied_at: applied_at.map(String::from),
            created_at: "2026-12-01T00:00:00Z".into(),
            updated_at: "2026-12-01T00:00:00Z".into(),
        }
    }

    fn h(id: i64, status: &str, at: &str) -> (i64, StatusChange) {
        (id, StatusChange { status: status.into(), changed_at: at.into() })
    }

    // Wednesday 2026-12-23
    fn now() -> DateTime<Utc> {
        parse("2026-12-23T12:00:00Z").unwrap()
    }

    fn sample() -> (Vec<Application>, Vec<(i64, StatusChange)>) {
        let apps = vec![
            app(1, "import", "Interview", Some("2026-12-02T10:00:00Z")),
            app(2, "import", "Rejected", Some("2026-12-21T10:00:00Z")),
            app(3, "manual", "Applied", Some("2026-12-22T10:00:00Z")),
            app(4, "manual", "Saved", None),
            app(5, "manual", "Offer", Some("2026-11-02T10:00:00Z")), // dragged straight to Offer
        ];
        let history = vec![
            h(1, "Saved", "2026-12-01T10:00:00Z"),
            h(1, "Applied", "2026-12-02T10:00:00Z"),
            h(1, "Screening", "2026-12-05T10:00:00Z"),
            h(1, "Interview", "2026-12-12T10:00:00Z"),
            h(2, "Saved", "2026-12-20T10:00:00Z"),
            h(2, "Applied", "2026-12-21T10:00:00Z"),
            h(2, "Rejected", "2026-12-22T10:00:00Z"),
            h(3, "Saved", "2026-12-22T09:00:00Z"),
            h(3, "Applied", "2026-12-22T10:00:00Z"),
            h(4, "Saved", "2026-12-22T11:00:00Z"),
            h(5, "Saved", "2026-11-01T10:00:00Z"),
            h(5, "Offer", "2026-11-02T10:00:00Z"),
        ];
        (apps, history)
    }

    #[test]
    fn funnel_counts_stages_reached_even_when_skipped() {
        let (apps, hist) = sample();
        let s = compute(&apps, &hist, now(), 5);
        let counts: Vec<usize> = s.funnel.iter().map(|f| f.reached).collect();
        // Saved: 5, Applied: 4 (1,2,3,5), Screening: 2 (1,5), Interview: 2 (1,5), Offer: 1 (5)
        assert_eq!(counts, vec![5, 4, 2, 2, 1]);
        assert_eq!(s.funnel[0].pct_of_previous, None);
        assert_eq!(s.funnel[1].pct_of_previous, Some(80.0));
        assert_eq!(s.funnel[4].pct_of_previous, Some(50.0));
    }

    #[test]
    fn response_rate_counts_replies_and_rejections() {
        let (apps, hist) = sample();
        let s = compute(&apps, &hist, now(), 5);
        assert_eq!((s.applied, s.responded), (4, 3)); // 3 hasn't heard back
        assert_eq!(s.response_rate, Some(75.0));
        let import = s.by_source.iter().find(|x| x.source == "import").unwrap();
        assert_eq!((import.total, import.applied, import.responded, import.response_rate), (2, 2, 2, Some(100.0)));
        let manual = s.by_source.iter().find(|x| x.source == "manual").unwrap();
        assert_eq!((manual.total, manual.applied, manual.responded), (3, 2, 1));
        assert_eq!(s.by_source[0].source, "manual", "most frequent source first");
    }

    #[test]
    fn average_time_in_stage_ignores_the_open_stage() {
        let (apps, hist) = sample();
        let s = compute(&apps, &hist, now(), 5);
        let get = |name: &str| s.avg_days_in_stage.iter().find(|t| t.status == name).unwrap();
        // Saved: apps 1, 2, 3, 5 left it after 1.0, 1.0, 1/24 and 1.0 days -> 0.76, rounded to 0.8.
        assert_eq!((get("Saved").avg_days, get("Saved").samples), (0.8, 4));
        // Applied: app 1 waited 3 days, app 2 one day; app 3 is still in Applied, so it has no end yet.
        assert_eq!((get("Applied").avg_days, get("Applied").samples), (2.0, 2));
        assert_eq!((get("Screening").avg_days, get("Screening").samples), (7.0, 1));
        assert!(s.avg_days_in_stage.iter().all(|t| t.status != "Interview"), "no one left Interview");
    }

    #[test]
    fn weekly_buckets_start_on_monday_and_cover_eight_weeks() {
        let (apps, hist) = sample();
        let s = compute(&apps, &hist, now(), 5);
        assert_eq!(s.weekly.len(), 8);
        assert_eq!(s.weekly.last().unwrap().week_start, "2026-12-21");
        assert_eq!(s.weekly[0].week_start, "2026-11-02");
        // Applied on Dec 21 (Mon) and Dec 22 (Tue) -> this week; Dec 2 -> week of Nov 30; Nov 2 -> first bucket.
        assert_eq!(s.applied_this_week, 2);
        assert_eq!(s.weekly.iter().find(|w| w.week_start == "2026-11-30").unwrap().applied, 1);
        assert_eq!(s.weekly[0].applied, 1);
        assert_eq!(s.weekly_goal, 5);
    }

    #[test]
    fn status_counts_follow_the_status_list() {
        let (apps, hist) = sample();
        let s = compute(&apps, &hist, now(), 5);
        assert_eq!(s.total, 5);
        assert_eq!(s.by_status[0], ("Saved".to_string(), 1));
        assert_eq!(s.by_status.len(), STATUSES.len());
    }

    #[test]
    fn empty_input_is_all_zeros() {
        let s = compute(&[], &[], now(), 3);
        assert_eq!((s.total, s.applied, s.response_rate), (0, 0, None));
        assert!(s.funnel.iter().all(|f| f.reached == 0 && f.pct_of_previous.is_none()));
        assert!(s.by_source.is_empty() && s.avg_days_in_stage.is_empty());
    }
}
