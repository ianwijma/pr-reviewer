//! Sequenced review submit for forges without an atomic review (Bitbucket, M4 spec 7.1).
//!
//! GitHub posts a whole review in one call. Bitbucket takes one call per comment, so the
//! server posts the steps in the order of the confirm dialog and remembers how far it got:
//!
//! 1. every draft line / file comment (draft rows go `draft -> posting -> posted | failed`),
//! 2. the summary as a PR comment, when there is one,
//! 3. the verdict call (`set_verdict`: approve, request changes),
//! 4. the verdict note, a short comment with the disclosure (decisions 11 and 24).
//!
//! The summary, verdict and note are rows of `submit_step`. A failure stops the run and
//! answers `{posted, total, failedAt, error}`; the retry is the same request and resumes at
//! the first step that is not posted. A step found in `posting` at retry (crash, lost
//! answer) is looked up among my own comments before it is posted again, so no comment is
//! posted twice. The M3 claim and lease, stale-draft and head checks apply: the head is read
//! before step 1 and again before step 3.

use std::collections::HashSet;
use std::sync::Arc;

use axum::Json;
use axum::http::StatusCode;
use jiff::Timestamp;
use prr_core::disclosure::{self, DISCLOSURE_NOTE};
use prr_core::model::{PrDetail, ServerEvent};
use prr_core::write::{
    AuditAction, AuditResult, ClaimOutcome, Draft, DraftState, DraftSubject, SubmitStep,
    SubmitStepKind, SubmitStepState,
};
use prr_forge::wire::{SubmitItemResult, SubmitResult, SubmitReviewRequest};
use prr_forge::{CommentSubject, ForgeError, NewComment, ReviewVerdict};

use crate::api::{ApiError, ApiResult, forge_message};
use crate::audit;
use crate::review::{Ctx, ReviewCache, forge_error, note_budget};
use crate::state::AppState;
use crate::write::{
    STALE_DRAFTS_MESSAGE, STALE_POSTING_SECS, head_changed, place, plural, review_action, thread_of,
};

/// Slack for the clock difference between this machine and the forge when comparing
/// "created since" times.
const CLOCK_SLACK_SECS: i64 = 60;

/// One submit per PR at a time in this process. The draft claim covers runs that have
/// drafts; this also covers a run of only a summary or a verdict.
struct RunGuard {
    cache: Arc<ReviewCache>,
    key: String,
}

impl RunGuard {
    fn acquire(cache: &Arc<ReviewCache>, key: &str) -> Option<Self> {
        cache.begin_submit(key).then(|| Self {
            cache: cache.clone(),
            key: key.to_owned(),
        })
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        self.cache.end_submit(&self.key);
    }
}

/// Why a run stopped.
enum Stop {
    Failed {
        at: &'static str,
        message: String,
    },
    /// The head moved before the verdict.
    HeadMoved,
}

/// The steps besides the draft comments that a request needs, in posting order.
fn needed_kinds(verdict: ReviewVerdict, has_summary: bool) -> Vec<SubmitStepKind> {
    let mut v = Vec::new();
    if has_summary {
        v.push(SubmitStepKind::Summary);
    }
    match verdict {
        ReviewVerdict::Comment => {}
        // Approve always gets the note (decision 11), also next to a summary.
        ReviewVerdict::Approve => v.extend([SubmitStepKind::Verdict, SubmitStepKind::Note]),
        // Request changes gets it only without summary text (decision 24).
        ReviewVerdict::RequestChanges => {
            v.push(SubmitStepKind::Verdict);
            if !has_summary {
                v.push(SubmitStepKind::Note);
            }
        }
    }
    v
}

fn step_name(kind: SubmitStepKind) -> &'static str {
    match kind {
        SubmitStepKind::Summary => "summary",
        SubmitStepKind::Verdict => "verdict",
        SubmitStepKind::Note => "note",
    }
}

/// FNV-1a: stable across runs and restarts (the run id is stored).
fn fingerprint(verdict: ReviewVerdict, summary: &str) -> u64 {
    let tag: &[u8] = match verdict {
        ReviewVerdict::Comment => b"comment",
        ReviewVerdict::Approve => b"approve",
        ReviewVerdict::RequestChanges => b"request",
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in tag.iter().chain(&[0u8]).chain(summary.as_bytes()) {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// `<start time>|<fingerprint of verdict and summary>`. A retry of the same review keeps
/// the run; a changed summary or verdict starts a new one.
fn new_run_id(verdict: ReviewVerdict, summary: &str) -> String {
    run_id_at(verdict, summary, Timestamp::now())
}

/// The run id of a review begun at `started` (a test hook: the tests write a run left
/// behind by a crash).
#[doc(hidden)]
pub fn run_id_at(verdict: ReviewVerdict, summary: &str, started: Timestamp) -> String {
    format!("{started}|{:016x}", fingerprint(verdict, summary))
}

fn run_started(run_id: &str) -> Timestamp {
    run_id
        .split('|')
        .next()
        .and_then(|s| s.parse::<Timestamp>().ok())
        .unwrap_or(Timestamp::UNIX_EPOCH)
}

fn before(t: Timestamp, secs: i64) -> Timestamp {
    Timestamp::from_second(t.as_second().saturating_sub(secs)).unwrap_or(t)
}

/// Text of a comment as compared by the dedupe: without the disclosure footer, the
/// "(file) " prefix of a file comment on the fallback line, and outer whitespace.
fn normalized(body: &str) -> String {
    let stripped = disclosure::strip(body);
    let t = stripped.trim();
    t.strip_prefix("(file) ").unwrap_or(t).trim().to_owned()
}

/// A comment of mine on the PR, made since `since`, with this text and not claimed yet.
fn find_pr_comment(
    d: &PrDetail,
    body: &str,
    since: Timestamp,
    used: &HashSet<String>,
) -> Option<String> {
    let want = normalized(body);
    d.comments
        .iter()
        .find(|c| {
            c.is_mine
                && c.created_at >= since
                && !used.contains(&c.id)
                && normalized(&c.body) == want
        })
        .map(|c| c.id.clone())
}

/// Same for a draft: a comment of mine in a thread on its path and line.
fn find_draft_comment(
    d: &PrDetail,
    draft: &Draft,
    since: Timestamp,
    used: &HashSet<String>,
) -> Option<String> {
    // The adapter rewrote suggestion fences before it posted the draft: compare with that.
    let want = normalized(&prr_bitbucket::write::rewritten_body(
        &draft.body,
        Some(&draft.path),
    ));
    d.threads
        .iter()
        .filter(|t| t.path == draft.path)
        .filter(|t| match draft.subject {
            // The fallback puts a file comment on line 1: any line of the file counts.
            DraftSubject::File => true,
            DraftSubject::Line => {
                t.line.or(t.original_line).map(i64::from) == draft.line
                    && Some(t.side) == draft.side
            }
        })
        .flat_map(|t| &t.comments)
        .find(|c| {
            c.is_mine
                && c.created_at >= since
                && !used.contains(&c.id)
                && normalized(&c.body) == want
        })
        .map(|c| c.id.clone())
}

/// A failed post whose outcome is unknown: the forge may have applied it and lost the
/// answer (timeout, dropped connection, gateway error 502 to 504). Other errors, a plain
/// 500 included, are refusals.
pub(crate) fn outcome_unknown(e: &ForgeError) -> bool {
    match e {
        ForgeError::Offline | ForgeError::Timeout => true,
        ForgeError::Http { status, .. } => matches!(*status, 502..=504),
        _ => false,
    }
}

fn comment_of(d: &Draft) -> NewComment {
    let t = thread_of(d);
    NewComment {
        subject: t.subject,
        path: Some(t.path),
        side: t.side,
        line: t.line,
        start_line: t.start_line,
        start_side: t.start_side,
        body: t.body,
    }
}

fn draft_audit(d: &Draft, verb: &str) -> (AuditAction, String) {
    let to_u32 = |v: Option<i64>| v.and_then(|v| u32::try_from(v).ok());
    match d.subject {
        DraftSubject::Line => (
            AuditAction::CommentLine,
            format!(
                "Line comment {verb} ({})",
                place(&d.path, to_u32(d.start_line), to_u32(d.line))
            ),
        ),
        DraftSubject::File => (
            AuditAction::CommentFile,
            format!("File comment {verb} ({})", d.path),
        ),
    }
}

/// One run of the sequence.
struct Run<'a> {
    st: &'a AppState,
    cx: &'a Ctx,
    key: &'a str,
    run_id: String,
    started: Timestamp,
    /// The head the drafts and the UI are on.
    head: String,
    verdict: ReviewVerdict,
    summary: &'a str,
    /// Drafts claimed for this attempt, in order.
    picked: Vec<Draft>,
    steps: Vec<(SubmitStepKind, SubmitStepState)>,
    /// Steps posted so far in this run, earlier attempts included.
    posted: u32,
    posted_drafts: HashSet<i64>,
    failing_draft: Option<(i64, String)>,
    /// Fresh PR detail, fetched once when a dedupe needs it.
    detail: Option<PrDetail>,
    /// Remote comments a dedupe already matched.
    used: HashSet<String>,
}

impl Run<'_> {
    fn state_of(&self, kind: SubmitStepKind) -> Option<SubmitStepState> {
        self.steps.iter().find(|(k, _)| *k == kind).map(|(_, s)| *s)
    }

    async fn put(
        &mut self,
        kind: SubmitStepKind,
        state: SubmitStepState,
        remote_id: Option<String>,
        error: Option<String>,
    ) {
        if let Some(slot) = self.steps.iter_mut().find(|(k, _)| *k == kind) {
            slot.1 = state;
        }
        if let Err(e) = self
            .st
            .db
            .put_submit_step(self.key, &self.run_id, kind, state, remote_id, error)
            .await
        {
            tracing::warn!("could not save a submit step: {e}");
        }
    }

    async fn audit(&self, action: AuditAction, summary: String, ok: bool, detail: Option<&str>) {
        let result = if ok {
            AuditResult::Ok
        } else {
            AuditResult::Failed
        };
        audit::record_in(
            self.st,
            &self.cx.pr,
            action,
            summary,
            result,
            detail,
            None,
            Some(self.run_id.clone()),
        )
        .await;
    }

    /// Fetch the PR (with my comments) once, for the dedupe lookups.
    async fn load_detail(&mut self) -> Result<(), ForgeError> {
        if self.detail.is_none() {
            let r = self.cx.adapter.get_pr(&self.cx.pr).await;
            note_budget(self.st, self.cx);
            self.detail = Some(r?);
        }
        Ok(())
    }

    /// The comment id of a draft of mine already on the PR, if any.
    async fn lookup_draft(&mut self, d: &Draft) -> Result<Option<String>, ForgeError> {
        self.load_detail().await?;
        let since = before(d.updated_at, CLOCK_SLACK_SECS);
        Ok(self
            .detail
            .as_ref()
            .and_then(|detail| find_draft_comment(detail, d, since, &self.used)))
    }

    /// The comment id of a PR-level comment of mine with this text, made since the run began.
    async fn lookup_pr_comment(&mut self, body: &str) -> Result<Option<String>, ForgeError> {
        self.load_detail().await?;
        let since = before(self.started, CLOCK_SLACK_SECS);
        Ok(self
            .detail
            .as_ref()
            .and_then(|detail| find_pr_comment(detail, body, since, &self.used)))
    }

    // ---- step 1: draft comments ----

    async fn post_drafts(&mut self) -> Result<(), Stop> {
        let picked = self.picked.clone();
        for (i, d) in picked.iter().enumerate() {
            // A draft claimed from `posting` may be on the forge already (crash, lost answer).
            if d.state == DraftState::Posting {
                match self.lookup_draft(d).await {
                    Ok(Some(remote)) => {
                        self.used.insert(remote.clone());
                        self.draft_posted(d, remote, "found").await;
                        continue;
                    }
                    Ok(None) => {}
                    // The lookup failed: the draft may still be on the forge.
                    Err(e) => return Err(self.draft_failed(&picked, i, &e, true).await),
                }
            }
            let r = self
                .cx
                .adapter
                .post_comment(&self.cx.pr, "", &self.head, comment_of(d))
                .await;
            note_budget(self.st, self.cx);
            match r {
                Ok(p) => self.draft_posted(d, p.id, "posted").await,
                Err(e) => {
                    let maybe_posted = outcome_unknown(&e);
                    return Err(self.draft_failed(&picked, i, &e, maybe_posted).await);
                }
            }
        }
        Ok(())
    }

    async fn draft_posted(&mut self, d: &Draft, remote: String, verb: &str) {
        if let Err(e) = self
            .st
            .db
            .set_draft_state(
                d.id,
                DraftState::Posted,
                None,
                Some(remote),
                Timestamp::now(),
            )
            .await
        {
            tracing::warn!("could not mark a draft posted: {e}");
        }
        self.posted_drafts.insert(d.id);
        self.posted += 1;
        let (action, summary) = draft_audit(d, verb);
        self.audit(action, summary, true, None).await;
    }

    /// Draft `i` failed: it goes to `failed`, the ones after it back to `draft`. With
    /// `maybe_posted` (the outcome is unknown) it stays `posting`, with the error, so the
    /// retry looks for it on the forge before it posts again.
    async fn draft_failed(
        &mut self,
        picked: &[Draft],
        i: usize,
        e: &ForgeError,
        maybe_posted: bool,
    ) -> Stop {
        let message = forge_message(e);
        let now = Timestamp::now();
        for (j, d) in picked.iter().enumerate().skip(i) {
            let (state, error) = if j == i {
                let state = if maybe_posted {
                    DraftState::Posting
                } else {
                    DraftState::Failed
                };
                (state, Some(message.clone()))
            } else {
                (DraftState::Draft, None)
            };
            if let Err(db) = self
                .st
                .db
                .set_draft_state(d.id, state, error, None, now)
                .await
            {
                tracing::warn!("could not reset a draft: {db}");
            }
        }
        self.failing_draft = Some((picked[i].id, message.clone()));
        let (action, summary) = draft_audit(&picked[i], "failed");
        self.audit(action, summary, false, Some(&e.to_string()))
            .await;
        Stop::Failed {
            at: "comment",
            message,
        }
    }

    // ---- steps 2 to 4 ----

    /// A PR comment step (summary or note), with the dedupe of a `posting` step.
    async fn comment_step(
        &mut self,
        kind: SubmitStepKind,
        body: String,
        label: &str,
    ) -> Result<(), Stop> {
        match self.state_of(kind) {
            None | Some(SubmitStepState::Posted) => return Ok(()),
            Some(SubmitStepState::Posting) => match self.lookup_pr_comment(&body).await {
                Ok(Some(remote)) => {
                    self.used.insert(remote.clone());
                    self.step_posted(kind, remote, AuditAction::CommentPr, label, "found")
                        .await;
                    return Ok(());
                }
                Ok(None) => {}
                Err(e) => {
                    return Err(self
                        .step_failed(kind, AuditAction::CommentPr, label, &e, true)
                        .await);
                }
            },
            Some(_) => {}
        }
        self.put(kind, SubmitStepState::Posting, None, None).await;
        let c = NewComment {
            subject: CommentSubject::Pr,
            path: None,
            side: None,
            line: None,
            start_line: None,
            start_side: None,
            body,
        };
        let r = self
            .cx
            .adapter
            .post_comment(&self.cx.pr, "", &self.head, c)
            .await;
        note_budget(self.st, self.cx);
        match r {
            Ok(p) => {
                self.step_posted(kind, p.id, AuditAction::CommentPr, label, "posted")
                    .await;
                Ok(())
            }
            Err(e) => {
                let maybe_posted = outcome_unknown(&e);
                Err(self
                    .step_failed(kind, AuditAction::CommentPr, label, &e, maybe_posted)
                    .await)
            }
        }
    }

    async fn step_posted(
        &mut self,
        kind: SubmitStepKind,
        remote: String,
        action: AuditAction,
        label: &str,
        verb: &str,
    ) {
        self.put(kind, SubmitStepState::Posted, Some(remote), None)
            .await;
        self.posted += 1;
        let summary = if verb == "posted" {
            format!("{label} posted")
        } else {
            format!("{label} found on the PR")
        };
        self.audit(action, summary, true, None).await;
    }

    async fn step_failed(
        &mut self,
        kind: SubmitStepKind,
        action: AuditAction,
        label: &str,
        e: &ForgeError,
        maybe_posted: bool,
    ) -> Stop {
        let message = forge_message(e);
        let state = if maybe_posted {
            SubmitStepState::Posting
        } else {
            SubmitStepState::Failed
        };
        self.put(kind, state, None, Some(message.clone())).await;
        self.audit(
            action,
            format!("{label} failed"),
            false,
            Some(&e.to_string()),
        )
        .await;
        Stop::Failed {
            at: step_name(kind),
            message,
        }
    }

    async fn verdict_step(&mut self) -> Result<(), Stop> {
        let kind = SubmitStepKind::Verdict;
        if matches!(self.state_of(kind), None | Some(SubmitStepState::Posted)) {
            return Ok(());
        }
        let (action, label) = match self.verdict {
            ReviewVerdict::Approve => (AuditAction::ReviewApprove, "Approval"),
            _ => (AuditAction::ReviewRequestChanges, "Change request"),
        };
        // The head again, before the verdict: a push since step 1 stops the run here.
        let live = self.cx.adapter.head_sha(&self.cx.pr).await;
        note_budget(self.st, self.cx);
        match live {
            Ok(h) if h == self.head => {}
            Ok(_) => return Err(Stop::HeadMoved),
            Err(e) => return Err(self.step_failed(kind, action, label, &e, false).await),
        }
        // A verdict left in `posting` is simply sent again: approving twice is a no-op, and
        // there is no comment to look up.
        self.put(kind, SubmitStepState::Posting, None, None).await;
        let r = self
            .cx
            .adapter
            .set_verdict(&self.cx.pr, self.verdict, true)
            .await;
        note_budget(self.st, self.cx);
        match r {
            Ok(()) => {
                self.step_posted(kind, String::new(), action, label, "posted")
                    .await;
                Ok(())
            }
            // The verdict has no comment to look up: a retry simply sends it again.
            Err(e) => Err(self.step_failed(kind, action, label, &e, false).await),
        }
    }

    async fn execute(&mut self) -> Result<(), Stop> {
        self.post_drafts().await?;
        if !self.summary.is_empty() {
            let body = disclosure::append(self.summary);
            self.comment_step(SubmitStepKind::Summary, body, "Review summary")
                .await?;
        }
        self.verdict_step().await?;
        self.comment_step(
            SubmitStepKind::Note,
            DISCLOSURE_NOTE.to_owned(),
            "Verdict note",
        )
        .await
    }
}

/// What the web gets: every draft of the request with its outcome, and the step counts.
struct Outcome<'a> {
    ids: &'a [i64],
    already: &'a HashSet<i64>,
    total: u32,
}

fn result_of(run: &Run<'_>, o: &Outcome<'_>, stop: Option<&Stop>) -> SubmitResult {
    let items = o
        .ids
        .iter()
        .map(|id| {
            let ok = o.already.contains(id) || run.posted_drafts.contains(id);
            let error = run
                .failing_draft
                .as_ref()
                .filter(|(f, _)| f == id)
                .map(|(_, m)| m.clone());
            SubmitItemResult {
                draft_id: *id,
                ok,
                error,
            }
        })
        .collect();
    let (error, failed_at, head_moved) = match stop {
        None => (None, None, false),
        Some(Stop::Failed { at, message }) => {
            (Some(message.clone()), Some((*at).to_owned()), false)
        }
        Some(Stop::HeadMoved) => (
            Some(crate::write::HEAD_CHANGED_MESSAGE.to_owned()),
            Some("verdict".to_owned()),
            true,
        ),
    };
    SubmitResult {
        ok: stop.is_none(),
        review_url: None,
        error,
        items,
        posted: run.posted,
        total: o.total,
        failed_at,
        head_changed: head_moved,
    }
}

/// The Bitbucket path of `POST /api/prs/:key/review` (M4 spec 7.1).
pub(crate) async fn submit_sequenced(
    st: &AppState,
    key: &str,
    cx: Ctx,
    req: SubmitReviewRequest,
    summary: String,
) -> ApiResult<Json<SubmitResult>> {
    // Head check before step 1 (a cheap call, not the whole PR).
    let live = cx.adapter.head_sha(&cx.pr).await;
    note_budget(st, &cx);
    let live = live.map_err(forge_error)?;
    if live != req.expected_head_sha {
        return Err(head_changed());
    }

    let mut ids = req.draft_ids.clone();
    ids.sort_unstable();
    ids.dedup();
    let unposted = st.db.list_drafts(key).await?;
    let mut already: HashSet<i64> = HashSet::new();
    let mut active: Vec<i64> = Vec::new();
    for id in &ids {
        if let Some(d) = unposted.iter().find(|d| d.id == *id) {
            // A draft written on an older commit must be moved or discarded first (decision 92).
            if d.head_sha != live {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "staleDrafts",
                    STALE_DRAFTS_MESSAGE,
                ));
            }
            active.push(*id);
        } else {
            // Posted by an earlier attempt of this review: nothing left to do for it.
            let posted = st
                .db
                .get_draft(*id)
                .await?
                .is_some_and(|d| d.pr_key == key && d.state == DraftState::Posted);
            if !posted {
                return Err(ApiError::bad_request(format!("unknown draft {id}")));
            }
            already.insert(*id);
        }
    }

    let kinds = needed_kinds(req.verdict, !summary.is_empty());
    if ids.is_empty() && kinds.is_empty() {
        return Err(ApiError::bad_request(
            "Nothing to submit: add a summary or at least one comment",
        ));
    }
    let busy = || {
        ApiError::new(
            StatusCode::CONFLICT,
            "draftBusy",
            "A review is already being posted",
        )
    };
    let Some(_guard) = RunGuard::acquire(&st.review, key) else {
        return Err(busy());
    };

    // The run: the open one when this is the same review again, else a new one.
    let print = format!("{:016x}", fingerprint(req.verdict, &summary));
    let mut rows: Vec<SubmitStep> = st.db.list_submit_steps(key).await?;
    // Another review (changed summary or verdict), or a run abandoned a day ago, starts over.
    let day_ago = before(Timestamp::now(), 24 * 3600);
    if rows
        .first()
        .is_some_and(|r| !r.run_id.ends_with(&print) || run_started(&r.run_id) < day_ago)
    {
        st.db.delete_submit_steps(key).await?;
        rows.clear();
    }
    let run_id = rows
        .first()
        .map_or_else(|| new_run_id(req.verdict, &summary), |r| r.run_id.clone());
    let mut steps: Vec<(SubmitStepKind, SubmitStepState)> = Vec::new();
    for kind in &kinds {
        let state = match rows.iter().find(|r| r.kind == *kind) {
            Some(r) => r.state,
            None => {
                st.db
                    .put_submit_step(key, &run_id, *kind, SubmitStepState::Pending, None, None)
                    .await?;
                SubmitStepState::Pending
            }
        };
        steps.push((*kind, state));
    }

    // One atomic claim, like the GitHub path: a second submit finds the drafts `posting`.
    let picked: Vec<Draft> = match st
        .db
        .claim_drafts_for_posting(key, &active, Timestamp::now(), STALE_POSTING_SECS)
        .await?
    {
        ClaimOutcome::Claimed(drafts) => drafts,
        ClaimOutcome::Unknown(id) => {
            return Err(ApiError::bad_request(format!("unknown draft {id}")));
        }
        ClaimOutcome::Busy => return Err(busy()),
    };

    let posted_steps = steps
        .iter()
        .filter(|(_, s)| *s == SubmitStepState::Posted)
        .count();
    let to_u32 = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let total = to_u32(ids.len() + kinds.len());
    let mut run = Run {
        st,
        cx: &cx,
        key,
        started: run_started(&run_id),
        run_id,
        head: live.clone(),
        verdict: req.verdict,
        summary: &summary,
        picked,
        steps,
        posted: to_u32(already.len() + posted_steps),
        posted_drafts: HashSet::new(),
        failing_draft: None,
        detail: None,
        used: HashSet::new(),
    };
    let outcome = Outcome {
        ids: &ids,
        already: &already,
        total,
    };

    let stopped = run.execute().await.err();
    let reply = result_of(&run, &outcome, stopped.as_ref());
    if stopped.is_none() {
        if let Err(e) = st.db.delete_submit_steps(key).await {
            tracing::warn!("could not clear the submit steps: {e}");
        }
        if let Err(e) = st.db.delete_review_draft(key).await {
            tracing::warn!("could not delete the review draft: {e}");
        }
        // Decision 87: the head this review was made on.
        if let Err(e) = st.db.set_last_reviewed_head_sha(key, &live).await {
            tracing::warn!("could not record the reviewed head: {e}");
        }
        let (action, label) = review_action(req.verdict);
        let text = if ids.is_empty() {
            label.to_owned()
        } else {
            format!("{label} with {}", plural(ids.len()))
        };
        run.audit(action, text, true, None).await;
    }
    // Something may be on the forge even when the run stopped: refresh the views.
    st.review.drop_pr(cx.account_id, key);
    st.sync.emit(ServerEvent::PrChanged {
        key: key.to_owned(),
    });
    Ok(Json(reply))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_follow_decisions_11_and_24() {
        use SubmitStepKind::{Note, Summary, Verdict};
        assert_eq!(needed_kinds(ReviewVerdict::Comment, false), vec![]);
        assert_eq!(needed_kinds(ReviewVerdict::Comment, true), vec![Summary]);
        // Approve: the note always, next to a summary too.
        assert_eq!(
            needed_kinds(ReviewVerdict::Approve, false),
            vec![Verdict, Note]
        );
        assert_eq!(
            needed_kinds(ReviewVerdict::Approve, true),
            vec![Summary, Verdict, Note]
        );
        // Request changes: the note only without summary text.
        assert_eq!(
            needed_kinds(ReviewVerdict::RequestChanges, false),
            vec![Verdict, Note]
        );
        assert_eq!(
            needed_kinds(ReviewVerdict::RequestChanges, true),
            vec![Summary, Verdict]
        );
    }

    #[test]
    fn dedupe_text_ignores_footer_and_file_prefix() {
        let a = disclosure::append("Looks off");
        assert_eq!(normalized(&a), "Looks off");
        assert_eq!(
            normalized(&disclosure::append("(file) Looks off")),
            "Looks off"
        );
        assert_eq!(normalized(DISCLOSURE_NOTE), "");
    }

    #[test]
    fn run_id_carries_start_and_fingerprint() {
        let id = new_run_id(ReviewVerdict::Approve, "x");
        assert!(id.ends_with(&format!(
            "{:016x}",
            fingerprint(ReviewVerdict::Approve, "x")
        )));
        assert!(run_started(&id) > Timestamp::UNIX_EPOCH);
        assert_ne!(
            fingerprint(ReviewVerdict::Approve, "x"),
            fingerprint(ReviewVerdict::RequestChanges, "x")
        );
    }
}
