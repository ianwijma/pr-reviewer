//! `GET /api/metrics` (M9 spec 4.5): the report, its filters, the 400s and the cookie check.
//! Data is seeded through the db helpers, relative to now.

use std::net::SocketAddr;
use std::sync::Arc;

use jiff::{SignedDuration, Timestamp};
use prr_core::ai::{
    Anchor, Category, DismissReason, EngineId, NewFinding, NewRun, RunKind, Severity,
};
use prr_core::db::{Db, NewMetricEvent};
use prr_core::metrics::MetricPrSeen;
use prr_core::review::DiffSide;
use prr_core::write::{AuditAction, AuditResult, NewAuditEntry};
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use reqwest::Client;
use serde_json::{Value, json};

const SESSION: &str = "session-token-FAKE";
const GH: &str = "github:github.com/o/r#1";
const BB: &str = "bitbucket:bitbucket.org/ws/repo#2";

struct NoAssets;
impl AssetSource for NoAssets {
    fn get(&self, _path: &str) -> Option<Asset> {
        None
    }
}

struct Env {
    addr: SocketAddr,
    c: Client,
    db: Db,
    _dir: tempfile::TempDir,
}

async fn start() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let paths = prr_core::paths::Paths::new(dir.path());
    let db = Db::open_in_memory().await.unwrap();
    let cfg = ServerConfig::new(0, SESSION.into(), Arc::new(NoAssets), paths, db.clone());
    let (addr, _h) = serve(cfg, std::future::pending()).await.unwrap();
    Env {
        addr,
        c: Client::new(),
        db,
        _dir: dir,
    }
}

impl Env {
    async fn get(&self, path: &str) -> (u16, Value) {
        let r = self
            .c
            .get(format!("http://{}{path}", self.addr))
            .header("cookie", format!("prr_session={SESSION}"))
            .send()
            .await
            .unwrap();
        let s = r.status().as_u16();
        (s, r.json().await.unwrap_or(Value::Null))
    }
}

fn ago(hours: i64) -> Timestamp {
    Timestamp::now()
        .checked_sub(SignedDuration::from_hours(hours))
        .unwrap()
}

fn event(
    key: &str,
    kind: &str,
    ms: Option<i64>,
    path: Option<&str>,
    at: Timestamp,
) -> NewMetricEvent {
    NewMetricEvent {
        pr_key: key.into(),
        kind: kind.into(),
        visible_ms: ms,
        path: path.map(str::to_owned),
        at,
    }
}

fn audit(action: AuditAction, key: &str, at: Timestamp) -> NewAuditEntry {
    NewAuditEntry {
        at,
        forge: key.split(':').next().unwrap().into(),
        pr_key: Some(key.into()),
        repo: Some("o/r".into()),
        number: key.rsplit_once('#').and_then(|(_, n)| n.parse().ok()),
        action,
        summary: String::new(),
        bulk_id: None,
        result: AuditResult::Ok,
        detail: None,
        url: None,
    }
}

fn seen(key: &str, repo: &str, title: &str) -> MetricPrSeen {
    let mut s = MetricPrSeen::from_key(key).unwrap();
    s.repo = repo.into();
    s.title = title.into();
    s.files_total = Some(4);
    s.lines_changed = Some(200);
    s
}

/// One GitHub PR reviewed and approved (merged), one Bitbucket PR approved without opening.
async fn seed(env: &Env) {
    let db = &env.db;
    db.upsert_metric_prs(vec![
        seen(GH, "github.com/o/r", "Add retries"),
        seen(BB, "bitbucket.org/ws/repo", "Bump deps"),
    ])
    .await
    .unwrap();
    db.insert_metric_events(vec![
        event(GH, "open", None, None, ago(30)),
        event(GH, "focus", Some(120_000), None, ago(29)),
        event(GH, "focus", Some(60_000), None, ago(28)),
        event(GH, "fileView", None, Some("a.rs"), ago(29)),
        event(GH, "fileView", None, Some("b.rs"), ago(29)),
    ])
    .await
    .unwrap();
    db.insert_audit(audit(AuditAction::CommentPr, GH, ago(27)))
        .await
        .unwrap();
    db.insert_audit(audit(AuditAction::ReviewApprove, GH, ago(26)))
        .await
        .unwrap();
    db.insert_audit(audit(AuditAction::PrMerge, GH, ago(25)))
        .await
        .unwrap();
    db.insert_audit(audit(AuditAction::ReviewApprove, BB, ago(24)))
        .await
        .unwrap();
    let run = db
        .insert_run(NewRun {
            pr_key: GH.into(),
            head_sha: "h".into(),
            engine: EngineId::ClaudeCode,
            model: None,
            kind: RunKind::Review,
            priority: 1,
            chat_session_id: None,
            retry_of: None,
            handed_over_from: None,
            now: ago(40),
        })
        .await
        .unwrap();
    let ids = db
        .insert_findings(
            (0..2)
                .map(|i| NewFinding {
                    run_id: run.id,
                    pr_key: GH.into(),
                    path: "a.rs".into(),
                    side: DiffSide::Right,
                    anchor: Anchor::Line,
                    start_line: Some(1),
                    end_line: Some(1),
                    severity: Severity::Low,
                    category: Category::Correctness,
                    title: format!("t{i}"),
                    body: "b".into(),
                    evidence: "e".into(),
                    confidence: 0.5,
                    in_diff: true,
                    now: ago(40),
                })
                .collect(),
        )
        .await
        .unwrap();
    for id in ids {
        db.dismiss_finding(id, DismissReason::NotReal, None, ago(20))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn empty_database_gives_zeros_and_empty_lists() {
    let env = start().await;
    let (s, v) = env.get("/api/metrics?days=30").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["tiles"]["prsReviewed"], 0);
    assert!(v["tiles"]["p75ReviewMs"].is_null());
    assert_eq!(
        v["tiles"]["prsReviewedByForge"],
        json!({"github": 0, "bitbucket": 0})
    );
    assert_eq!(v["previous"]["prsReviewed"], 0);
    assert_eq!(v["depthSpeed"], json!([]));
    assert_eq!(v["precision"], json!([]));
    assert_eq!(v["repos"], json!([]));
    assert_eq!(v["reverts"]["approvedMerged"], 0);
    assert_eq!(v["reverts"]["approvedNotMerged"], 0);
    assert_eq!(v["reverts"]["followups"], json!([]));
    assert_eq!(v["reverts"]["inWindow"], json!([]));
    // Days default to 30; the series is exactly one point per day, all gaps.
    let (_, d) = env.get("/api/metrics").await;
    assert_eq!(d["timeInReview"].as_array().unwrap().len(), 30);
    assert!(d["timeInReview"][0]["p75Ms"].is_null());
}

#[tokio::test]
async fn report_holds_the_tiles_precision_and_reverts() {
    let env = start().await;
    seed(&env).await;
    let (s, v) = env.get("/api/metrics?days=7").await;
    assert_eq!(s, 200, "{v}");
    let t = &v["tiles"];
    assert_eq!(t["prsReviewed"], 2);
    assert_eq!(
        t["prsReviewedByForge"],
        json!({"github": 1, "bitbucket": 1})
    );
    assert_eq!(t["p75ReviewMs"], 180_000.0);
    assert_eq!(t["p50ReviewMs"], 180_000.0);
    assert_eq!(t["medianDepth"], 0.5);
    // One comment over 400 lines of the two reviewed PRs.
    assert_eq!(t["commentsPer100Lines"], 0.25);
    assert!(t["p75FirstActionMs"].is_number());
    assert_eq!(v["depthSpeed"].as_array().unwrap().len(), 1);
    assert_eq!(v["depthSpeed"][0]["prKey"], GH);
    assert_eq!(v["depthSpeed"][0]["title"], "Add retries");
    assert_eq!(v["precision"][0]["category"], "correctness");
    assert_eq!(v["precision"][0]["engine"], "claude-code");
    assert_eq!(v["precision"][0]["dismissed"], 2);
    assert_eq!(v["precision"][0]["alarm"], true);
    assert_eq!(v["reverts"]["approvedMerged"], 1);
    assert_eq!(v["reverts"]["inWindow"][0]["prKey"], GH);
    assert_eq!(v["repos"].as_array().unwrap().len(), 2);
    assert!(v["range"]["from"].is_string() && v["range"]["to"].is_string());
}

#[tokio::test]
async fn filters_by_forge_and_repo() {
    let env = start().await;
    seed(&env).await;
    let (_, v) = env.get("/api/metrics?days=7&forge=bitbucket").await;
    assert_eq!(v["tiles"]["prsReviewed"], 1);
    assert_eq!(
        v["tiles"]["prsReviewedByForge"],
        json!({"github": 0, "bitbucket": 1})
    );
    assert_eq!(v["precision"], json!([]));
    assert_eq!(
        v["repos"].as_array().unwrap().len(),
        2,
        "the filter menu is not filtered"
    );
    let (_, v) = env.get("/api/metrics?days=7&repo=github.com/o/r").await;
    assert_eq!(v["tiles"]["prsReviewed"], 1);
    assert_eq!(v["reverts"]["approvedMerged"], 1);
    let (_, v) = env
        .get("/api/metrics?days=7&forge=github&repo=bitbucket.org/ws/repo")
        .await;
    assert_eq!(v["tiles"]["prsReviewed"], 0);
}

#[tokio::test]
async fn bad_params_are_400() {
    let env = start().await;
    for p in ["days=0", "days=14", "days=abc", "days=7&forge=gitlab"] {
        let (s, _) = env.get(&format!("/api/metrics?{p}")).await;
        assert_eq!(s, 400, "{p}");
    }
    for d in [7, 30, 90] {
        let (s, _) = env.get(&format!("/api/metrics?days={d}")).await;
        assert_eq!(s, 200);
    }
}

#[tokio::test]
async fn needs_the_session_cookie() {
    let env = start().await;
    let r = Client::new()
        .get(format!("http://{}/api/metrics?days=7", env.addr))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 403);
}

#[tokio::test]
async fn an_open_event_notes_the_pr() {
    let env = start().await;
    let (s, _) = {
        let r = env
            .c
            .post(format!("http://{}/api/metrics/events", env.addr))
            .header("cookie", format!("prr_session={SESSION}"))
            .json(&json!({"events": [
                {"prKey": GH, "kind": "open", "at": Timestamp::now().to_string()}
            ]}))
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), ())
    };
    assert_eq!(s, 204);
    let pr = env.db.get_metric_pr(GH).await.unwrap().unwrap();
    assert_eq!(
        (pr.forge.as_str(), pr.repo.as_str(), pr.number),
        ("github", "github.com/o/r", 1)
    );
}
