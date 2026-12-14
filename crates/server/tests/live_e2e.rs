//! Live e2e harness (decisions 217, 218): the real server in-process against the real GitHub and
//! Bitbucket APIs, one test per forge. Skips cleanly when the credentials are not set.
//!
//! Env, GitHub: `PRR_LIVE_GITHUB_TOKEN`, `PRR_LIVE_GITHUB_WRITE_REPO` (default
//! `ianwijma/prr-sandbox`). Bitbucket: `PRR_LIVE_BITBUCKET_EMAIL`, `PRR_LIVE_BITBUCKET_TOKEN`;
//! the write repo is fixed to `iwijma/prr-test-repo`. Optional: `PRR_LIVE_GITHUB_PR`,
//! `PRR_LIVE_BITBUCKET_PR` (PR number to use), `PRR_LIVE_AI=1` (step 7),
//! `PRR_LIVE_AI_ENGINE` (`claude-code`, `codex`).
//!
//! Run: `cargo test -p prr-server --test live_e2e -- --nocapture --test-threads=1`.
//!
//! Credentials are never printed: every text that can reach the output goes through `scrub`.

use std::net::SocketAddr;
use std::panic::AssertUnwindSafe;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::FutureExt as _;
use prr_core::db::Db;
use prr_core::paths::Paths;
use prr_core::secrets::MemoryStore;
use prr_server::{Asset, AssetSource, ServerConfig, serve};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};

const SESSION: &str = "live-e2e-session-token";
const BB_WRITE_REPO: &str = "iwijma/prr-test-repo";
const GH_DEFAULT_WRITE_REPO: &str = "ianwijma/prr-sandbox";
/// Safety stop of the step 3 cursor walk.
const MAX_SEARCH_PAGES: usize = 200;
const SCOPE_REASON: &str =
    "token lacks write:repository; open a PR in the write repo by hand or add the scope";
const STEPS: [&str; 10] = [
    "connect",
    "first repo page",
    "search write repo",
    "watch + sync",
    "inbox lists open PR",
    "PR detail, files, patch",
    "AI review",
    "comment, reply, delete",
    "verdict",
    "re-sync after new commit",
];

struct NoAssets;
impl AssetSource for NoAssets {
    fn get(&self, _path: &str) -> Option<Asset> {
        None
    }
}

// ---- config ----

#[derive(Clone)]
struct Cfg {
    forge: &'static str,
    owner: String,
    name: String,
    email: Option<String>,
    token: String,
    /// `PRR_LIVE_*_PR`.
    pr: Option<u64>,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn split_repo(full: &str) -> (String, String) {
    match full.split_once('/') {
        Some((o, n)) if !o.is_empty() && !n.is_empty() && !n.contains('/') => {
            (o.to_owned(), n.to_owned())
        }
        _ => panic!("write repo must look like owner/name"),
    }
}

/// `Err(names of the unset variables)` when the credentials are not all there.
fn load_cfg(forge: &'static str) -> Result<Cfg, Vec<&'static str>> {
    if forge == "github" {
        let Some(token) = env("PRR_LIVE_GITHUB_TOKEN") else {
            return Err(vec!["PRR_LIVE_GITHUB_TOKEN"]);
        };
        let full =
            env("PRR_LIVE_GITHUB_WRITE_REPO").unwrap_or_else(|| GH_DEFAULT_WRITE_REPO.into());
        let (owner, name) = split_repo(&full);
        return Ok(Cfg {
            forge,
            owner,
            name,
            email: None,
            token,
            pr: env("PRR_LIVE_GITHUB_PR").and_then(|s| s.parse().ok()),
        });
    }
    // Decision 218: the Bitbucket write repo is fixed. Refuse anything else.
    if let Some(other) = env("PRR_LIVE_BITBUCKET_WRITE_REPO") {
        assert_eq!(
            other, BB_WRITE_REPO,
            "PRR_LIVE_BITBUCKET_WRITE_REPO must be {BB_WRITE_REPO} (decision 218)"
        );
    }
    let (email, token) = (
        env("PRR_LIVE_BITBUCKET_EMAIL"),
        env("PRR_LIVE_BITBUCKET_TOKEN"),
    );
    let (Some(email), Some(token)) = (email.clone(), token.clone()) else {
        let mut missing = Vec::new();
        if email.is_none() {
            missing.push("PRR_LIVE_BITBUCKET_EMAIL");
        }
        if token.is_none() {
            missing.push("PRR_LIVE_BITBUCKET_TOKEN");
        }
        return Err(missing);
    };
    let (owner, name) = split_repo(BB_WRITE_REPO);
    Ok(Cfg {
        forge,
        owner,
        name,
        email: Some(email),
        token,
        pr: env("PRR_LIVE_BITBUCKET_PR").and_then(|s| s.parse().ok()),
    })
}

fn scrub(cfg: &Cfg, s: &str) -> String {
    let mut out = s.replace(&cfg.token, "***");
    if let Some(e) = &cfg.email {
        out = out.replace(e, "***");
    }
    out
}

fn short(s: &str) -> String {
    s.chars().take(200).collect()
}

fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", pct(k), pct(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn stamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

// ---- report ----

enum Out {
    Pass(String),
    Fail(String),
    Skip(String),
}

#[derive(Default)]
struct Report {
    rows: Vec<(usize, Out, Duration)>,
}

impl Report {
    fn add(&mut self, step: usize, out: Out, took: Duration) {
        self.rows.push((step, out, took));
    }

    fn failed(&self) -> bool {
        self.rows.iter().any(|(_, o, _)| matches!(o, Out::Fail(_)))
    }

    fn print(&self, forge: &str) {
        println!("\nlive e2e {forge}");
        println!(
            "{:>2}  {:<26} {:<5} {:>7}  detail",
            "#", "step", "res", "ms"
        );
        for (n, out, took) in &self.rows {
            let (tag, detail) = match out {
                Out::Pass(d) => ("pass", d),
                Out::Fail(d) => ("FAIL", d),
                Out::Skip(d) => ("skip", d),
            };
            println!(
                "{:>2}  {:<26} {:<5} {:>7}  {}",
                n,
                STEPS[n - 1],
                tag,
                took.as_millis(),
                detail
            );
        }
    }
}

// ---- the server under test ----

struct Srv {
    addr: SocketAddr,
    c: Client,
    cfg: Cfg,
    _dir: tempfile::TempDir,
}

async fn start(cfg: &Cfg) -> Srv {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path());
    let db = Db::open_in_memory().await.unwrap();
    let mut sc = ServerConfig::new(0, SESSION.into(), std::sync::Arc::new(NoAssets), paths, db);
    sc.secrets = Some(Box::new(MemoryStore::new()));
    // The real APIs: no override, not even from the environment.
    sc.github_api_url = Some("https://api.github.com".into());
    sc.bitbucket_api_url = Some("https://api.bitbucket.org/2.0".into());
    sc.poll_interval = Duration::from_secs(3600);
    let (addr, _h) = serve(sc, std::future::pending()).await.unwrap();
    Srv {
        addr,
        c: Client::new(),
        cfg: cfg.clone(),
        _dir: dir,
    }
}

impl Srv {
    async fn call(&self, m: Method, path: &str, body: Option<&Value>) -> (u16, Value) {
        let mut rb = self
            .c
            .request(m, format!("http://{}{path}", self.addr))
            .header("cookie", format!("prr_session={SESSION}"));
        if let Some(b) = body {
            rb = rb.json(b);
        }
        match rb.send().await {
            Ok(r) => {
                let st = r.status().as_u16();
                let text = r.text().await.unwrap_or_default();
                let v = serde_json::from_str(&text).unwrap_or(Value::String(text));
                (st, v)
            }
            Err(e) => (0, json!({ "error": e.to_string() })),
        }
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        self.call(Method::GET, path, None).await
    }

    async fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        self.call(Method::POST, path, Some(body)).await
    }

    fn why(&self, status: u16, v: &Value) -> String {
        let msg = v["error"]
            .as_str()
            .map_or_else(|| v.to_string(), str::to_owned);
        scrub(&self.cfg, &format!("HTTP {status}: {}", short(&msg)))
    }
}

// ---- direct forge API (create a PR, push a commit, clean up) ----

enum GitErr {
    /// 403: the token cannot write.
    Scope,
    Other(String),
}

/// A 403 body that names a missing token permission: Bitbucket "lack one or more required
/// privilege scopes", GitHub "Resource not accessible by (personal access token|integration)".
fn missing_scope_body(body: &str) -> bool {
    let b = body.to_lowercase();
    b.contains("privilege scopes")
        || b.contains("resource not accessible")
        || b.contains("missing scope")
        || b.contains("required scope")
}

struct Git {
    c: Client,
    cfg: Cfg,
    /// A branch this run made, tracked as soon as it exists (cleanup deletes it even when the
    /// PR was never created).
    branch: std::sync::Mutex<Option<String>>,
}

impl Git {
    fn new(cfg: &Cfg) -> Self {
        Self {
            c: Client::builder()
                .user_agent("prr-live-e2e")
                .build()
                .unwrap(),
            cfg: cfg.clone(),
            branch: std::sync::Mutex::new(None),
        }
    }

    fn track_branch(&self, branch: &str) {
        *self.branch.lock().unwrap() = Some(branch.to_owned());
    }

    fn tracked_branch(&self) -> Option<String> {
        self.branch.lock().unwrap().clone()
    }

    fn base(&self) -> String {
        let (o, n) = (&self.cfg.owner, &self.cfg.name);
        if self.cfg.forge == "github" {
            format!("https://api.github.com/repos/{o}/{n}")
        } else {
            format!("https://api.bitbucket.org/2.0/repositories/{o}/{n}")
        }
    }

    fn req(&self, m: Method, path: &str) -> RequestBuilder {
        self.auth(self.c.request(m, format!("{}{path}", self.base())))
    }

    fn auth(&self, rb: RequestBuilder) -> RequestBuilder {
        match &self.cfg.email {
            Some(email) => rb.basic_auth(email, Some(&self.cfg.token)),
            None => rb
                .bearer_auth(&self.cfg.token)
                .header("accept", "application/vnd.github+json"),
        }
    }

    async fn send(&self, rb: RequestBuilder) -> Result<Value, GitErr> {
        self.send_page(rb).await.map(|(v, _)| v)
    }

    /// Like `send`, plus the URL of the next page: GitHub's `Link: rel="next"` header.
    async fn send_page(&self, rb: RequestBuilder) -> Result<(Value, Option<String>), GitErr> {
        let r = rb
            .send()
            .await
            .map_err(|e| GitErr::Other(scrub(&self.cfg, &e.to_string())))?;
        let st = r.status();
        let link_next = r
            .headers()
            .get_all("link")
            .iter()
            .filter_map(|h| h.to_str().ok())
            .flat_map(|h| h.split(','))
            .find(|part| part.contains("rel=\"next\""))
            .and_then(|part| {
                let (a, b) = (part.find('<')?, part.find('>')?);
                part.get(a + 1..b).map(str::to_string)
            });
        let text = r.text().await.unwrap_or_default();
        // Only a 403 that says the scope is missing is "cannot write"; any other 403 (a rate
        // limit, say) is a step failure.
        if st.as_u16() == 403 && missing_scope_body(&text) {
            return Err(GitErr::Scope);
        }
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if !st.is_success() {
            let msg = v["message"]
                .as_str()
                .or_else(|| v["error"]["message"].as_str())
                .unwrap_or("");
            return Err(GitErr::Other(scrub(
                &self.cfg,
                &format!("HTTP {}: {}", st.as_u16(), short(msg)),
            )));
        }
        Ok((v, link_next))
    }

    /// (default branch, its head sha)
    async fn default_branch(&self) -> Result<(String, String), GitErr> {
        let repo = self.send(self.req(Method::GET, "")).await?;
        if self.cfg.forge == "github" {
            let name = repo["default_branch"].as_str().unwrap_or("main").to_owned();
            let r = self
                .send(self.req(Method::GET, &format!("/git/ref/heads/{}", pct(&name))))
                .await?;
            let sha = r["object"]["sha"].as_str().unwrap_or("").to_owned();
            Ok((name, sha))
        } else {
            let name = repo["mainbranch"]["name"]
                .as_str()
                .unwrap_or("main")
                .to_owned();
            let r = self
                .send(self.req(Method::GET, &format!("/refs/branches/{}", pct(&name))))
                .await?;
            let sha = r["target"]["hash"].as_str().unwrap_or("").to_owned();
            Ok((name, sha))
        }
    }

    /// One new file on `branch` (the branch is created from `parent` when given).
    async fn commit_file(
        &self,
        branch: &str,
        parent: Option<&str>,
        path: &str,
        text: &str,
    ) -> Result<(), GitErr> {
        if self.cfg.forge == "github" {
            let body = json!({ "message": "prr live e2e", "content": b64(text.as_bytes()), "branch": branch });
            self.send(
                self.req(Method::PUT, &format!("/contents/{path}"))
                    .json(&body),
            )
            .await?;
        } else {
            let mut pairs = vec![
                (path, text),
                ("message", "prr live e2e"),
                ("branch", branch),
            ];
            if let Some(p) = parent {
                pairs.push(("parents", p));
            }
            let rb = self
                .req(Method::POST, "/src")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(form(&pairs));
            self.send(rb).await?;
        }
        Ok(())
    }

    /// Branch with one commit and a PR on the default branch. Returns the PR number.
    async fn create_pr(&self, branch: &str, st: u64) -> Result<u64, GitErr> {
        let (default, sha) = self.default_branch().await?;
        let path = format!("prr-e2e/{st}-1.txt");
        let title = format!("prr live e2e {st}");
        if self.cfg.forge == "github" {
            let body = json!({ "ref": format!("refs/heads/{branch}"), "sha": sha });
            self.send(self.req(Method::POST, "/git/refs").json(&body))
                .await?;
            self.track_branch(branch);
            self.commit_file(branch, None, &path, "prr live e2e\n")
                .await?;
            let body = json!({ "title": title, "head": branch, "base": default });
            let pr = self
                .send(self.req(Method::POST, "/pulls").json(&body))
                .await?;
            Ok(pr["number"].as_u64().unwrap_or(0))
        } else {
            // The commit creates the branch on Bitbucket. Track the name first: a commit that
            // fails half way may still have made it (cleanup tolerates a 404).
            self.track_branch(branch);
            self.commit_file(branch, Some(&sha), &path, "prr live e2e\n")
                .await?;
            let body = json!({
                "title": title,
                "source": { "branch": { "name": branch } },
                "destination": { "branch": { "name": default } },
                "close_source_branch": true,
            });
            let pr = self
                .send(self.req(Method::POST, "/pullrequests").json(&body))
                .await?;
            Ok(pr["id"].as_u64().unwrap_or(0))
        }
    }

    /// Numbers of the open PRs of the write repo, straight from the forge API (read scope), so
    /// the run knows at once whether it has to create one instead of waiting for the inbox.
    async fn open_prs(&self) -> Result<Vec<u64>, GitErr> {
        let (path, key) = if self.cfg.forge == "github" {
            ("/pulls?state=open&per_page=100", "number")
        } else {
            ("/pullrequests?state=OPEN&pagelen=50&fields=values.id", "id")
        };
        // Follow the pagination (Bitbucket `next`, GitHub `Link: rel="next"`), at most 10 pages.
        let mut out = Vec::new();
        let mut rb = self.req(Method::GET, path);
        for _ in 0..10 {
            let (v, link_next) = self.send_page(rb).await?;
            let list = if self.cfg.forge == "github" {
                v.as_array()
            } else {
                v["values"].as_array()
            };
            out.extend(list.into_iter().flatten().filter_map(|p| p[key].as_u64()));
            let next = if self.cfg.forge == "github" {
                link_next
            } else {
                v["next"].as_str().map(str::to_string)
            };
            match next {
                Some(url) => rb = self.auth(self.c.get(url)),
                None => break,
            }
        }
        Ok(out)
    }

    async fn close_pr(&self, number: u64) -> Result<(), GitErr> {
        if self.cfg.forge == "github" {
            let body = json!({ "state": "closed" });
            self.send(
                self.req(Method::PATCH, &format!("/pulls/{number}"))
                    .json(&body),
            )
            .await?;
        } else {
            self.send(self.req(Method::POST, &format!("/pullrequests/{number}/decline")))
                .await?;
        }
        Ok(())
    }

    async fn delete_branch(&self, branch: &str) -> Result<(), GitErr> {
        let path = if self.cfg.forge == "github" {
            format!("/git/refs/heads/{branch}")
        } else {
            format!("/refs/branches/{branch}")
        };
        // The branch is tracked before the call that creates it; when that call was refused
        // the branch does not exist and there is nothing to clean up (read scope is enough).
        let exists = self
            .req(Method::GET, &path)
            .send()
            .await
            .map_err(|e| GitErr::Other(scrub(&self.cfg, &e.to_string())))?
            .status();
        if exists.as_u16() == 404 {
            return Ok(());
        }
        self.send(self.req(Method::DELETE, &path)).await?;
        Ok(())
    }
}

// ---- the run ----

struct Pr {
    key: String,
    number: u64,
    head_sha: String,
}

struct Run {
    cfg: Cfg,
    srv: Srv,
    git: Git,
    stamp: u64,
    connected: bool,
    pr: Option<Pr>,
    /// Why there is no PR (steps 6-10 skip with it).
    no_pr: Option<String>,
    first_path: Option<String>,
    /// (branch, PR number) of what this run created.
    created: Option<(String, u64)>,
    /// A Bitbucket change request is posted and not yet withdrawn.
    verdict_open: bool,
}

impl Run {
    async fn new(cfg: Cfg) -> Self {
        Self {
            srv: start(&cfg).await,
            git: Git::new(&cfg),
            cfg,
            stamp: stamp(),
            connected: false,
            pr: None,
            no_pr: None,
            first_path: None,
            created: None,
            verdict_open: false,
        }
    }

    fn repo(&self) -> String {
        format!("{}/{}", self.cfg.owner, self.cfg.name)
    }

    fn blocked(&self, n: usize) -> Option<String> {
        if n > 1 && !self.connected {
            return Some("connect failed".into());
        }
        if n >= 6 && self.pr.is_none() {
            return Some(
                self.no_pr
                    .clone()
                    .unwrap_or_else(|| "no open PR in the write repo".into()),
            );
        }
        None
    }

    async fn step(&mut self, n: usize) -> Out {
        match n {
            1 => self.s1().await,
            2 => self.s2().await,
            3 => self.s3().await,
            4 => self.s4().await,
            5 => self.s5().await,
            6 => self.s6().await,
            7 => self.s7().await,
            8 => self.s8().await,
            9 => self.s9().await,
            _ => self.s10().await,
        }
    }

    fn key_path(&self) -> String {
        pct(&self.pr.as_ref().map(|p| p.key.clone()).unwrap_or_default())
    }

    async fn s1(&mut self) -> Out {
        let body = match &self.cfg.email {
            Some(e) => json!({ "email": e, "token": self.cfg.token }),
            None => json!({ "token": self.cfg.token }),
        };
        let (st, v) = self
            .srv
            .post(&format!("/api/accounts/{}", self.cfg.forge), &body)
            .await;
        if st == 200 {
            self.connected = true;
            Out::Pass(format!("account {}", v["login"].as_str().unwrap_or("?")))
        } else {
            Out::Fail(self.srv.why(st, &v))
        }
    }

    async fn s2(&mut self) -> Out {
        let (st, v) = self
            .srv
            .get(&format!("/api/forges/{}/repos/page", self.cfg.forge))
            .await;
        if st != 200 {
            return Out::Fail(self.srv.why(st, &v));
        }
        let n = v["repos"].as_array().map_or(0, Vec::len);
        let warnings = v["warnings"].as_array().map_or(0, Vec::len);
        let more = !v["nextCursor"].is_null();
        Out::Pass(format!(
            "{n} repos, more pages: {more}, {warnings} warnings"
        ))
    }

    /// Follows `nextCursor` until the write repo is found or the list ends.
    async fn s3(&mut self) -> Out {
        let want = self.repo();
        let mut cursor: Option<String> = None;
        for page in 1..=MAX_SEARCH_PAGES {
            let mut path = format!(
                "/api/forges/{}/repos/page?q={}",
                self.cfg.forge,
                pct(&self.cfg.name)
            );
            if let Some(c) = &cursor {
                path.push_str(&format!("&cursor={}", pct(c)));
            }
            let (st, v) = self.srv.get(&path).await;
            if st != 200 {
                return Out::Fail(format!("page {page}: {}", self.srv.why(st, &v)));
            }
            let found = v["repos"].as_array().is_some_and(|rs| {
                rs.iter().any(|r| {
                    format!(
                        "{}/{}",
                        r["owner"].as_str().unwrap_or(""),
                        r["name"].as_str().unwrap_or("")
                    )
                    .eq_ignore_ascii_case(&want)
                })
            });
            if found {
                return Out::Pass(format!("found {want} on search page {page}"));
            }
            match v["nextCursor"].as_str() {
                Some(c) => cursor = Some(c.to_owned()),
                None => {
                    return Out::Fail(format!(
                        "{want} not in the search result ({page} pages, list ended)"
                    ));
                }
            }
        }
        Out::Fail(format!(
            "{want} not found within {MAX_SEARCH_PAGES} search pages"
        ))
    }

    async fn s4(&mut self) -> Out {
        let body = json!({
            "forge": self.cfg.forge,
            "repos": [{ "forge": self.cfg.forge, "owner": self.cfg.owner, "name": self.cfg.name }],
        });
        let (st, v) = self
            .srv
            .call(Method::PUT, "/api/watched-repos", Some(&body))
            .await;
        if !(200..300).contains(&st) {
            return Out::Fail(self.srv.why(st, &v));
        }
        let (st, v) = self.srv.post("/api/sync", &json!({})).await;
        if (200..300).contains(&st) {
            Out::Pass(format!("watching {} only, sync started", self.repo()))
        } else {
            Out::Fail(self.srv.why(st, &v))
        }
    }

    /// Polls the inbox for an open PR of the write repo (`want`: that number, else the newest).
    async fn find_pr(&self, want: Option<u64>, secs: u64) -> Result<Option<Pr>, String> {
        let deadline = Instant::now() + Duration::from_secs(secs);
        let repo = self.repo();
        let mut last_sync = Instant::now();
        loop {
            let (st, v) = self.srv.get("/api/inbox").await;
            if st != 200 {
                return Err(self.srv.why(st, &v));
            }
            let best = v["prs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| {
                    p["repo"]
                        .as_str()
                        .is_some_and(|r| r.eq_ignore_ascii_case(&repo))
                        && p["state"] == "open"
                        && want.is_none_or(|w| p["ref"]["number"].as_u64() == Some(w))
                })
                .max_by_key(|p| p["ref"]["number"].as_u64().unwrap_or(0));
            if let Some(p) = best {
                return Ok(Some(Pr {
                    key: p["prKey"].as_str().unwrap_or("").to_owned(),
                    number: p["ref"]["number"].as_u64().unwrap_or(0),
                    head_sha: p["headSha"].as_str().unwrap_or("").to_owned(),
                }));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            if last_sync.elapsed() >= Duration::from_secs(15) {
                last_sync = Instant::now();
                self.srv.post("/api/sync", &json!({})).await;
            }
        }
    }

    async fn s5(&mut self) -> Out {
        let want = self.cfg.pr;
        // Ask the forge first: an open PR is only worth waiting for in the inbox when it exists.
        let open = match self.git.open_prs().await {
            Ok(o) => o,
            Err(e) => return Out::Fail(format!("listing open PRs: {}", gerr(&e))),
        };
        if let Some(w) = want
            && !open.contains(&w)
        {
            return Out::Fail(format!("PR #{w} is not an open PR of {}", self.repo()));
        }
        if !open.is_empty() {
            return match self.find_pr(want, 90).await {
                Err(e) => Out::Fail(e),
                Ok(Some(pr)) => {
                    let d = format!("PR #{} is open", pr.number);
                    self.pr = Some(pr);
                    Out::Pass(d)
                }
                Ok(None) => Out::Fail(format!(
                    "open PR #{} exists on the forge but did not reach the prr inbox within 90 s ({})",
                    want.unwrap_or(open[0]),
                    self.repo()
                )),
            };
        }
        // No open PR: make one at once.
        let branch = format!("prr-e2e-{}", self.stamp);
        match self.git.create_pr(&branch, self.stamp).await {
            Err(GitErr::Scope) => {
                self.no_pr = Some(SCOPE_REASON.into());
                Out::Skip(SCOPE_REASON.into())
            }
            Err(GitErr::Other(m)) => Out::Fail(format!("no open PR, creating one failed: {m}")),
            Ok(number) => {
                self.created = Some((branch, number));
                self.srv.post("/api/sync", &json!({})).await;
                match self.find_pr(Some(number), 90).await {
                    Ok(Some(pr)) => {
                        self.pr = Some(pr);
                        Out::Pass(format!("created PR #{number} (no open PR existed)"))
                    }
                    Ok(None) => Out::Fail(format!("created PR #{number} never reached the inbox")),
                    Err(e) => Out::Fail(e),
                }
            }
        }
    }

    async fn detail(&self) -> Result<Value, String> {
        let (st, v) = self.srv.get(&format!("/api/prs/{}", self.key_path())).await;
        if st == 200 {
            Ok(v)
        } else {
            Err(self.srv.why(st, &v))
        }
    }

    async fn s6(&mut self) -> Out {
        let d = match self.detail().await {
            Ok(d) => d,
            Err(e) => return Out::Fail(format!("detail: {e}")),
        };
        let head = d["headSha"].as_str().unwrap_or("").to_owned();
        if head.is_empty() {
            return Out::Fail("detail has no headSha".into());
        }
        if let Some(pr) = self.pr.as_mut() {
            pr.head_sha = head;
        }
        let (st, v) = self
            .srv
            .get(&format!("/api/prs/{}/files", self.key_path()))
            .await;
        if st != 200 {
            return Out::Fail(format!("files: {}", self.srv.why(st, &v)));
        }
        let files = v["files"].as_array().cloned().unwrap_or_default();
        let Some(path) = files.first().and_then(|f| f["path"].as_str()) else {
            return Out::Skip("PR has no changed files; patch not fetched".into());
        };
        self.first_path = Some(path.to_owned());
        let (st, p) = self
            .srv
            .get(&format!(
                "/api/prs/{}/files/patch?path={}",
                self.key_path(),
                pct(path)
            ))
            .await;
        if st != 200 {
            return Out::Fail(format!("patch: {}", self.srv.why(st, &p)));
        }
        let len = p["patch"].as_str().map_or(0, str::len);
        Out::Pass(format!(
            "{} files, patch of the first: {len} bytes",
            files.len()
        ))
    }

    async fn s7(&mut self) -> Out {
        if env("PRR_LIVE_AI").as_deref() != Some("1") {
            return Out::Skip("set PRR_LIVE_AI=1 to run the AI review".into());
        }
        let engine = env("PRR_LIVE_AI_ENGINE").unwrap_or_else(|| "claude-code".into());
        let key = self.pr.as_ref().map(|p| p.key.clone()).unwrap_or_default();
        let body = json!({ "prKeys": [key], "engine": engine, "origin": "pr" });
        let (st, v) = self.srv.post("/api/ai/reviews", &body).await;
        if st != 200 {
            return Out::Fail(self.srv.why(st, &v));
        }
        let Some(id) = v["queued"][0]["id"].as_i64() else {
            return Out::Skip(format!(
                "review not queued: {}",
                short(&v["skipped"][0].to_string())
            ));
        };
        let deadline = Instant::now() + Duration::from_secs(600);
        loop {
            let (st, j) = self.srv.get(&format!("/api/ai/jobs/{id}")).await;
            if st != 200 {
                return Out::Fail(self.srv.why(st, &j));
            }
            match j["run"]["state"].as_str().unwrap_or("") {
                "done" => return Out::Pass(format!("job {id} done")),
                s @ ("failed" | "cancelled") => return Out::Fail(format!("job {id} {s}")),
                _ => {}
            }
            if Instant::now() >= deadline {
                return Out::Fail(format!("job {id} still running after 600s"));
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }

    /// Deletes every comment of mine that carries `marker`, replies first. Returns the count.
    async fn delete_marked(&self, marker: &str) -> Result<usize, String> {
        let d = self.detail().await?;
        let mut ids: Vec<String> = Vec::new();
        let mut take = |cs: &Value| {
            for c in cs.as_array().into_iter().flatten() {
                if c["isMine"] == true && c["body"].as_str().is_some_and(|b| b.contains(marker)) {
                    ids.push(c["id"].as_str().unwrap_or("").to_owned());
                }
            }
        };
        take(&d["comments"]);
        for t in d["threads"].as_array().into_iter().flatten() {
            take(&t["comments"]);
        }
        let mut errs = Vec::new();
        for id in ids.iter().rev() {
            let (st, v) = self
                .srv
                .call(
                    Method::DELETE,
                    &format!("/api/prs/{}/comments/{}", self.key_path(), pct(id)),
                    None,
                )
                .await;
            if !(200..300).contains(&st) {
                errs.push(self.srv.why(st, &v));
            }
        }
        if errs.is_empty() {
            Ok(ids.len())
        } else {
            Err(format!("delete: {}", errs.join("; ")))
        }
    }

    async fn s8_post(&self, marker: &str) -> Result<String, String> {
        let key = self.key_path();
        let (st, v) = self
            .srv
            .post(
                &format!("/api/prs/{key}/comments"),
                &json!({ "subject": "pr", "body": format!("prr live e2e comment {marker}") }),
            )
            .await;
        if st != 200 {
            return Err(format!("comment: {}", self.srv.why(st, &v)));
        }
        let d = self.detail().await?;
        let root = d["comments"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| c["isMine"] == true && c["body"].as_str().is_some_and(|b| b.contains(marker)))
            .and_then(|c| c["id"].as_str())
            .map(str::to_owned)
            .ok_or("posted comment not found in the PR detail")?;
        // Bitbucket replies to the PR comment; GitHub needs a review thread: a file comment.
        let target = if d["caps"]["prCommentReplies"] == true {
            root
        } else {
            let (Some(path), Some(head)) = (&self.first_path, d["headSha"].as_str()) else {
                return Ok("commented; reply skipped (no file for a thread)".into());
            };
            let body = json!({
                "subject": "file",
                "path": path,
                "body": format!("prr live e2e file comment {marker}"),
                "expectedHeadSha": head,
            });
            let (st, v) = self
                .srv
                .post(&format!("/api/prs/{key}/comments"), &body)
                .await;
            if st != 200 {
                return Err(format!("file comment: {}", self.srv.why(st, &v)));
            }
            let d = self.detail().await?;
            d["threads"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|t| {
                    t["comments"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|c| c["body"].as_str().is_some_and(|b| b.contains(marker)))
                })
                .and_then(|t| t["id"].as_str())
                .map(str::to_owned)
                .ok_or("file comment thread not found in the PR detail")?
        };
        let (st, v) = self
            .srv
            .post(
                &format!("/api/prs/{key}/threads/{}/replies", pct(&target)),
                &json!({ "body": format!("prr live e2e reply {marker}") }),
            )
            .await;
        if st != 200 {
            return Err(format!("reply: {}", self.srv.why(st, &v)));
        }
        Ok("commented and replied".into())
    }

    async fn s8(&mut self) -> Out {
        let marker = format!("prr-e2e-{}", self.stamp);
        let posted = self.s8_post(&marker).await;
        // Always clean up, also after a failed post.
        let cleaned = self.delete_marked(&marker).await;
        match (posted, cleaned) {
            (Ok(d), Ok(n)) => Out::Pass(format!("{d}; deleted {n}")),
            (Err(e), Ok(n)) => Out::Fail(format!("{e}; deleted {n}")),
            (Ok(_), Err(e)) => Out::Fail(e),
            (Err(a), Err(b)) => Out::Fail(format!("{a}; {b}")),
        }
    }

    async fn s9(&mut self) -> Out {
        let d = match self.detail().await {
            Ok(d) => d,
            Err(e) => return Out::Fail(e),
        };
        let key = self.key_path();
        let head = d["headSha"].as_str().unwrap_or("").to_owned();
        // GitHub cannot delete a submitted review: its body stays minimal. Bitbucket's summary
        // is a PR comment carrying the marker, which cleanup deletes.
        let summary = if self.cfg.forge == "github" {
            "prr-e2e".to_owned()
        } else {
            format!("prr live e2e verdict prr-e2e-{}", self.stamp)
        };
        let verdict = if self.cfg.forge == "github" {
            "comment"
        } else {
            let own = d["summary"]["author"]["login"].as_str() == d["viewer"].as_str();
            if own || self.created.is_some() {
                return Out::Skip(
                    "PR is authored by the token's user; Bitbucket refuses a change request on an own PR"
                        .into(),
                );
            }
            "requestChanges"
        };
        let body = json!({
            "verdict": verdict,
            "summary": summary,
            "draftIds": [],
            "expectedHeadSha": head,
        });
        let (st, v) = self
            .srv
            .post(&format!("/api/prs/{key}/review"), &body)
            .await;
        if st != 200 {
            return Out::Fail(format!("review: {}", self.srv.why(st, &v)));
        }
        if v["ok"] != true {
            return Out::Fail(format!(
                "review refused: {}",
                scrub(&self.cfg, &short(v["error"].as_str().unwrap_or("?")))
            ));
        }
        if self.cfg.forge == "github" {
            return Out::Pass(
                "comment review posted; GitHub cannot delete or withdraw a submitted review, so \
                 it stays on the PR with the minimal body \"prr-e2e\""
                    .into(),
            );
        }
        self.verdict_open = true;
        match self.withdraw().await {
            Ok(()) => Out::Pass(
                "change request posted and withdrawn; summary comment cleaned up at the end".into(),
            ),
            Err(e) => Out::Fail(e),
        }
    }

    async fn withdraw(&mut self) -> Result<(), String> {
        let (st, v) = self
            .srv
            .post(
                &format!("/api/prs/{}/withdraw", self.key_path()),
                &json!({ "verdict": "requestChanges" }),
            )
            .await;
        if st == 200 {
            self.verdict_open = false;
            Ok(())
        } else {
            Err(format!("withdraw: {}", self.srv.why(st, &v)))
        }
    }

    async fn s10(&mut self) -> Out {
        let Some((branch, _)) = self.created.clone() else {
            return Out::Skip(
                "PR not created by this run; no commit is pushed to an existing branch".into(),
            );
        };
        let old = self
            .pr
            .as_ref()
            .map(|p| p.head_sha.clone())
            .unwrap_or_default();
        let path = format!("prr-e2e/{}-2.txt", self.stamp);
        match self
            .git
            .commit_file(&branch, None, &path, "second commit\n")
            .await
        {
            Ok(()) => {}
            Err(GitErr::Scope) => return Out::Skip(SCOPE_REASON.into()),
            Err(GitErr::Other(m)) => return Out::Fail(format!("push: {m}")),
        }
        let key = self.pr.as_ref().map(|p| p.key.clone()).unwrap_or_default();
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            self.srv.post("/api/sync", &json!({})).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
            let (st, v) = self.srv.get("/api/inbox").await;
            if st == 200 {
                let new = v["prs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|p| p["prKey"] == key.as_str())
                    .and_then(|p| p["headSha"].as_str());
                // Bitbucket gives short hashes in some places and full ones in others: the same
                // commit in two lengths is not a new head.
                let same = |h: &str| !old.is_empty() && (h.starts_with(&old) || old.starts_with(h));
                if let Some(h) = new.filter(|h| !same(h)) {
                    let (a, b) = (
                        old.chars().take(7).collect::<String>(),
                        h.chars().take(7).collect::<String>(),
                    );
                    return Out::Pass(format!("head {a} -> {b}"));
                }
            }
            if Instant::now() >= deadline {
                return Out::Fail("inbox still shows the old head after 90s".into());
            }
        }
    }

    /// Runs the steps in order, recording each one.
    async fn run_steps(&mut self, rep: &mut Report) {
        for n in 1..=10 {
            let t = Instant::now();
            let out = match self.blocked(n) {
                Some(reason) => Out::Skip(reason),
                None => self.step(n).await,
            };
            rep.add(n, out, t.elapsed());
        }
    }

    /// Removes what the run made: a still-open change request, every marked comment (also the
    /// step 9 summary on Bitbucket), the PR it created, a branch it made. Runs after the steps
    /// even when one failed or panicked. Returns what went wrong.
    async fn cleanup(&mut self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.pr.is_some() {
            if self.verdict_open
                && let Err(e) = self.withdraw().await
            {
                notes.push(e);
            }
            let marker = format!("prr-e2e-{}", self.stamp);
            match self.delete_marked(&marker).await {
                Ok(0) => {}
                Ok(n) => println!("cleanup: deleted {n} marked comment(s)"),
                Err(e) => notes.push(e),
            }
        }
        if let Some((_, number)) = &self.created
            && let Err(e) = self.git.close_pr(*number).await
        {
            notes.push(format!("close PR #{number}: {}", gerr(&e)));
        }
        if let Some(branch) = self.git.tracked_branch()
            && let Err(e) = self.git.delete_branch(&branch).await
            && !matches!(&e, GitErr::Other(m) if m.starts_with("HTTP 404"))
        {
            notes.push(format!("delete branch {branch}: {}", gerr(&e)));
        }
        notes
    }
}

fn gerr(e: &GitErr) -> String {
    match e {
        GitErr::Scope => SCOPE_REASON.into(),
        GitErr::Other(m) => m.clone(),
    }
}

async fn live(forge: &'static str) {
    let cfg = match load_cfg(forge) {
        Ok(c) => c,
        Err(missing) => {
            eprintln!("live e2e skipped: set {}", missing.join(", "));
            return;
        }
    };
    let mut run = Run::new(cfg).await;
    let mut rep = Report::default();
    // Steps, then cleanup (also after a panic), then the asserts.
    let steps = AssertUnwindSafe(run.run_steps(&mut rep))
        .catch_unwind()
        .await;
    let notes = run.cleanup().await;
    rep.print(forge);
    for n in &notes {
        println!("cleanup: {n}");
    }
    if let Err(panic) = steps {
        std::panic::resume_unwind(panic);
    }
    assert!(
        !rep.failed(),
        "live e2e {forge}: a step failed (see the table)"
    );
    assert!(notes.is_empty(), "live e2e {forge}: cleanup incomplete");
}

#[test]
fn only_a_missing_scope_403_means_cannot_write() {
    assert!(missing_scope_body(
        r#"{"error":{"message":"Your credentials lack one or more required privilege scopes."}}"#
    ));
    assert!(missing_scope_body(
        r#"{"message":"Resource not accessible by personal access token"}"#
    ));
    assert!(!missing_scope_body(
        r#"{"message":"API rate limit exceeded for user"}"#
    ));
    assert!(!missing_scope_body(""));
}

#[tokio::test]
async fn live_github() {
    live("github").await;
}

#[tokio::test]
async fn live_bitbucket() {
    live("bitbucket").await;
}
