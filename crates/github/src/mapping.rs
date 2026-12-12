//! GraphQL nodes to the unified model: sections, my state, CI, bots.

use std::collections::HashMap;

use prr_core::model::{
    Author, CiState, Forge, Label, MyState, PrRef, PrState, PrSummary, ReviewDecision, Section,
    WatchedReason,
};
use prr_forge::{ForgeError, ForgeResult};

use crate::inbox::{PrNode, SearchOutcome};

pub const SEARCH_REVIEW_REQUESTED: &str = "reviewRequested";
pub const SEARCH_AUTHORED: &str = "authored";
pub const SEARCH_REVIEWED_BY: &str = "reviewedBy";
pub const SEARCH_WATCHED_PREFIX: &str = "watched";
/// One search per watched person (`people0`, `people1`, ...). Must not start with
/// [`SEARCH_WATCHED_PREFIX`]: that prefix means the watched-repo searches.
pub const SEARCH_PEOPLE_PREFIX: &str = "people";

/// Truncation name for an alias (`watched3` and `watched0` are one search, so are `people*`).
pub fn search_name(alias: &str) -> &str {
    if alias.starts_with(SEARCH_WATCHED_PREFIX) {
        SEARCH_WATCHED_PREFIX
    } else if alias.starts_with(SEARCH_PEOPLE_PREFIX) {
        SEARCH_PEOPLE_PREFIX
    } else {
        alias
    }
}

/// The section a search feeds, `None` for the reviewed-by search (it only sets `my_state`).
pub fn search_section(alias: &str) -> Option<Section> {
    match search_name(alias) {
        SEARCH_REVIEW_REQUESTED => Some(Section::ReviewRequested),
        SEARCH_AUTHORED => Some(Section::Mine),
        SEARCH_WATCHED_PREFIX => Some(Section::Watched),
        SEARCH_PEOPLE_PREFIX => Some(Section::WatchedAuthor),
        _ => None,
    }
}

pub fn is_bot(typename: Option<&str>, login: &str) -> bool {
    typename == Some("Bot") || login.ends_with("[bot]")
}

pub fn ci_state(state: Option<&str>) -> CiState {
    match state {
        Some("SUCCESS") => CiState::Success,
        Some("FAILURE") => CiState::Failure,
        Some("PENDING" | "EXPECTED") => CiState::Pending,
        Some("ERROR") => CiState::Error,
        _ => CiState::None,
    }
}

pub(crate) fn review_decision(d: Option<&str>) -> ReviewDecision {
    match d {
        Some("APPROVED") => ReviewDecision::Approved,
        Some("CHANGES_REQUESTED") => ReviewDecision::ChangesRequested,
        Some("REVIEW_REQUIRED") => ReviewDecision::ReviewRequired,
        _ => ReviewDecision::None,
    }
}

fn section_rank(s: Section) -> u8 {
    match s {
        Section::ReviewRequested => 0,
        Section::ChangesSinceReview => 1,
        Section::Mine => 2,
        Section::Watched => 3,
        Section::WatchedAuthor => 4,
        Section::Done => 5,
        Section::Snoozed => 6,
    }
}

/// The viewer's latest review commit, if the viewer reviewed this PR.
/// `Some(None)`: reviewed, commit unknown.
fn viewer_review_oid<'a>(node: &'a PrNode, viewer: &str) -> Option<Option<&'a str>> {
    // `myReviews` is filtered by the viewer on the server, so it is reliable
    // even when `latestReviews` (first 10 reviewers) misses the viewer.
    if let Some(mine) = node
        .my_reviews
        .as_ref()
        .and_then(|r| r.nodes.iter().flatten().next_back())
    {
        return Some(mine.commit.as_ref().map(|c| c.oid.as_str()));
    }
    let reviews = node.latest_reviews.as_ref()?;
    reviews
        .nodes
        .iter()
        .flatten()
        .find(|r| {
            r.author
                .as_ref()
                .is_some_and(|a| a.login.eq_ignore_ascii_case(viewer))
        })
        .map(|r| r.commit.as_ref().map(|c| c.oid.as_str()))
}

/// `pr_key` of a node, as `PrRef::pr_key` makes it (empty when the repo name is malformed).
pub(crate) fn node_pr_key(node: &PrNode, host: &str) -> String {
    node.repository
        .name_with_owner
        .split_once('/')
        .map(|(owner, repo)| {
            PrRef {
                forge: Forge::Github,
                host: host.to_owned(),
                owner: owner.to_owned(),
                repo: repo.to_owned(),
                number: node.number,
            }
            .pr_key()
        })
        .unwrap_or_default()
}

/// External contributor (decision 203): `authorAssociation` of a first-time or outside author
/// (FIRST_TIME_CONTRIBUTOR, FIRST_TIMER, CONTRIBUTOR, NONE) or a PR from a fork.
/// A bot is never external (decision 207): it gets the Bot chip instead.
fn is_external(node: &PrNode) -> bool {
    let bot = node
        .author
        .as_ref()
        .is_some_and(|a| is_bot(a.typename.as_deref(), &a.login));
    !bot && (node.is_cross_repository == Some(true)
        || matches!(
            node.author_association.as_deref(),
            Some("FIRST_TIME_CONTRIBUTOR" | "FIRST_TIMER" | "CONTRIBUTOR" | "NONE")
        ))
}

/// Pure mapping of one node. `sections` must not yet hold `ChangesSinceReview`.
fn map_node(
    node: &PrNode,
    host: &str,
    viewer: &str,
    mut sections: Vec<Section>,
    in_reviewed_by_search: bool,
) -> ForgeResult<PrSummary> {
    let (owner, repo) = node
        .repository
        .name_with_owner
        .split_once('/')
        .ok_or_else(|| ForgeError::Decode("bad nameWithOwner".into()))?;
    let state = match node.state.as_str() {
        "OPEN" => PrState::Open,
        "MERGED" => PrState::Merged,
        "CLOSED" => PrState::Closed,
        other => return Err(ForgeError::Decode(format!("unknown PR state {other}"))),
    };
    let my_state = match viewer_review_oid(node, viewer) {
        Some(Some(oid)) if oid != node.head_ref_oid => MyState::ChangedSinceReview,
        Some(_) => MyState::Reviewed,
        None if in_reviewed_by_search => MyState::Reviewed,
        None => MyState::New,
    };
    if my_state == MyState::ChangedSinceReview {
        sections.push(Section::ChangesSinceReview);
    }
    sections.sort_by_key(|s| section_rank(*s));
    sections.dedup();

    let (login, typename, avatar_url) = match &node.author {
        Some(a) => (a.login.clone(), a.typename.as_deref(), a.avatar_url.clone()),
        None => ("ghost".to_owned(), None, None),
    };
    let pr_ref = PrRef {
        forge: Forge::Github,
        host: host.to_owned(),
        owner: owner.to_owned(),
        repo: repo.to_owned(),
        number: node.number,
    };
    let rollup = node
        .commits
        .as_ref()
        .and_then(|c| c.nodes.iter().flatten().next_back())
        .and_then(|c| c.commit.status_check_rollup.as_ref())
        .map(|r| r.state.as_str());
    Ok(PrSummary {
        pr_key: pr_ref.pr_key(),
        pr_ref,
        id: node.id.clone(),
        url: node.url.clone(),
        repo: node.repository.name_with_owner.clone(),
        title: node.title.clone(),
        author: Author {
            is_bot: is_bot(typename, &login),
            login,
            avatar_url,
            display_name: None,
            id: None,
        },
        state,
        draft: node.is_draft,
        created_at: node.created_at,
        updated_at: node.updated_at,
        head_sha: node.head_ref_oid.clone(),
        base_sha: node.base_ref_oid.clone(),
        additions: node.additions,
        deletions: node.deletions,
        files_count: node.changed_files,
        comments_count: node.total_comments_count.unwrap_or(0),
        ci_state: ci_state(rollup),
        review_decision: review_decision(node.review_decision.as_deref()),
        my_state,
        labels: node
            .labels
            .as_ref()
            .map(|l| {
                l.nodes
                    .iter()
                    .flatten()
                    .map(|l| Label {
                        name: l.name.clone(),
                        color: l.color.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        sections,
        watched_by: vec![],
        local_tags: vec![],
        done_until_sha: None,
        snoozed_until: None,
        snooze_until_update_at: None,
        risk: None,
        paths: node
            .files
            .as_ref()
            .map(|f| f.nodes.iter().flatten().map(|n| n.path.clone()).collect()),
        first_time_author: node
            .author_association
            .as_deref()
            .map(|a| matches!(a, "FIRST_TIME_CONTRIBUTOR" | "FIRST_TIMER")),
        external_contributor: is_external(node),
        lockfile_lines: node.files.as_ref().map(|f| {
            f.nodes
                .iter()
                .flatten()
                .filter(|n| prr_core::noise::is_lockfile(&n.path))
                .map(|n| n.additions.saturating_add(n.deletions))
                .fold(0, u32::saturating_add)
        }),
        reviewed_head: None,
        reviewed_read_for: None,
        clusters: vec![],
    })
}

/// Summary of one PR outside the inbox (the review screen header). Sections
/// are only the ones derivable from the node itself.
pub(crate) fn map_summary(node: &PrNode, host: &str, viewer: &str) -> ForgeResult<PrSummary> {
    map_node(node, host, viewer, Vec::new(), false)
}

/// Merge all searches: one `PrSummary` per PR with the union of its sections.
/// PRs without any section (reviewed, unchanged, not mine, not watched) are dropped.
#[cfg(test)]
pub fn map_inbox(
    viewer: &str,
    host: &str,
    searches: &[SearchOutcome],
) -> ForgeResult<Vec<PrSummary>> {
    map_inbox_with_people(viewer, host, searches, &HashMap::new())
}

/// [`map_inbox`] with the reasons of the people searches: `reasons` maps the alias of a people
/// search to the groups and person it stands for.
pub fn map_inbox_with_people(
    viewer: &str,
    host: &str,
    searches: &[SearchOutcome],
    reasons: &HashMap<String, Vec<WatchedReason>>,
) -> ForgeResult<Vec<PrSummary>> {
    struct Acc<'a> {
        node: &'a PrNode,
        sections: Vec<Section>,
        reviewed_by: bool,
        watched_by: Vec<WatchedReason>,
    }
    let mut order: Vec<Acc> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for s in searches {
        let section = search_section(&s.alias);
        let reviewed_by = search_name(&s.alias) == SEARCH_REVIEWED_BY;
        let why = reasons.get(&s.alias);
        for node in &s.nodes {
            let i = *index.entry(node.id.as_str()).or_insert_with(|| {
                order.push(Acc {
                    node,
                    sections: Vec::new(),
                    reviewed_by: false,
                    watched_by: Vec::new(),
                });
                order.len() - 1
            });
            if let Some(sec) = section {
                order[i].sections.push(sec);
            }
            if section == Some(Section::WatchedAuthor) {
                for r in why.into_iter().flatten() {
                    if !order[i].watched_by.contains(r) {
                        order[i].watched_by.push(r.clone());
                    }
                }
            }
            order[i].reviewed_by |= reviewed_by;
        }
    }
    let mut out = Vec::new();
    for acc in order {
        let mut pr = map_node(acc.node, host, viewer, acc.sections, acc.reviewed_by)?;
        pr.watched_by = acc.watched_by;
        if !pr.sections.is_empty() {
            out.push(pr);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(id: &str, number: u32, head: &str, extra: serde_json::Value) -> PrNode {
        let mut v = json!({
            "id": id, "number": number, "url": format!("https://github.com/o/r/pull/{number}"),
            "title": "t", "state": "OPEN", "isDraft": false,
            "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-02T10:00:00Z",
            "headRefOid": head, "baseRefOid": "base", "additions": 1, "deletions": 2,
            "changedFiles": 1, "totalCommentsCount": 3, "reviewDecision": null,
            "repository": {"nameWithOwner": "o/r"},
            "author": {"login": "alice", "__typename": "User", "avatarUrl": null},
            "labels": {"nodes": []}, "latestReviews": {"nodes": []},
            "commits": {"nodes": [{"commit": {"statusCheckRollup": null}}]}
        });
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    fn search(alias: &str, nodes: Vec<PrNode>) -> SearchOutcome {
        SearchOutcome {
            alias: alias.into(),
            issue_count: nodes.len() as u64,
            nodes,
            failed: false,
        }
    }

    #[test]
    fn external_contributor_from_association_or_fork() {
        let ext = |extra: serde_json::Value| {
            map_summary(&node("1", 1, "h", extra), "github.com", "me")
                .unwrap()
                .external_contributor
        };
        for a in [
            "FIRST_TIME_CONTRIBUTOR",
            "FIRST_TIMER",
            "CONTRIBUTOR",
            "NONE",
        ] {
            assert!(ext(json!({"authorAssociation": a})), "{a}");
        }
        for a in ["OWNER", "MEMBER", "COLLABORATOR"] {
            assert!(!ext(json!({"authorAssociation": a})), "{a}");
        }
        // A fork PR is external whatever the association says; a same-repo PR is not.
        assert!(ext(
            json!({"authorAssociation": "MEMBER", "isCrossRepository": true})
        ));
        assert!(!ext(
            json!({"authorAssociation": "MEMBER", "isCrossRepository": false})
        ));
        // Neither field sent (old cache, detail query without them): not flagged.
        assert!(!ext(json!({})));
        // A bot is never external, whatever its association (decision 207).
        let bot = json!({"login": "dependabot[bot]", "__typename": "Bot", "avatarUrl": null});
        assert!(!ext(json!({"authorAssociation": "NONE", "author": bot})));
        assert!(!ext(json!({"isCrossRepository": true, "author": bot})));
    }

    #[test]
    fn paths_and_first_time_author_are_mapped() {
        let n = node(
            "1",
            1,
            "h",
            json!({
                "authorAssociation": "FIRST_TIMER",
                "files": {"totalCount": 2, "pageInfo": {"hasNextPage": false, "endCursor": null},
                          "nodes": [{"path": "a.rs", "additions": 5, "deletions": 1},
                                    {"path": "web/pnpm-lock.yaml", "additions": 300, "deletions": 20}]}
            }),
        );
        let out = map_inbox("me", "github.com", &[search(SEARCH_AUTHORED, vec![n])]).unwrap();
        assert_eq!(out[0].lockfile_lines, Some(320));
        assert_eq!(
            out[0].paths.as_deref(),
            Some(&["a.rs".to_owned(), "web/pnpm-lock.yaml".to_owned()][..])
        );
        assert_eq!(out[0].first_time_author, Some(true));
        // Other associations are not first-time; a node without the fields is unknown.
        let n = node("2", 2, "h", json!({"authorAssociation": "MEMBER"}));
        let out = map_inbox("me", "github.com", &[search(SEARCH_AUTHORED, vec![n])]).unwrap();
        assert_eq!(out[0].first_time_author, Some(false));
        assert!(out[0].paths.is_none());
        let n = node(
            "3",
            3,
            "h",
            json!({"authorAssociation": "FIRST_TIME_CONTRIBUTOR"}),
        );
        let out = map_inbox("me", "github.com", &[search(SEARCH_AUTHORED, vec![n])]).unwrap();
        assert_eq!(out[0].first_time_author, Some(true));
    }

    fn review(login: &str, oid: &str) -> serde_json::Value {
        json!({"latestReviews": {"nodes": [
            {"author": {"login": login}, "state": "COMMENTED", "commit": {"oid": oid}, "submittedAt": "2026-12-01T11:00:00Z"}
        ]}})
    }

    #[test]
    fn union_of_sections_and_dedupe() {
        let a = node("A", 1, "h1", json!({}));
        let out = map_inbox(
            "me",
            "github.com",
            &[
                search("reviewRequested", vec![a.clone()]),
                search("authored", vec![a.clone()]),
                search("watched0", vec![a.clone()]),
                search("watched1", vec![a]),
            ],
        )
        .unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].sections,
            vec![Section::ReviewRequested, Section::Mine, Section::Watched]
        );
        assert_eq!(out[0].pr_key, "github:github.com/o/r#1");
        assert_eq!(out[0].my_state, MyState::New);
        assert_eq!(out[0].comments_count, 3);
        assert_eq!(out[0].ci_state, CiState::None);
    }

    #[test]
    fn changed_since_review_and_reviewed() {
        let old = node("A", 1, "head2", review("Me", "head1"));
        let same = node("B", 2, "head1", review("me", "head1"));
        let other = node("C", 3, "head1", review("someone", "head0"));
        let out = map_inbox(
            "me",
            "github.com",
            &[
                search("reviewedBy", vec![old.clone(), same.clone()]),
                search("watched0", vec![old, same, other]),
            ],
        )
        .unwrap();
        assert_eq!(out[0].my_state, MyState::ChangedSinceReview);
        assert_eq!(
            out[0].sections,
            vec![Section::ChangesSinceReview, Section::Watched]
        );
        assert_eq!(out[1].my_state, MyState::Reviewed);
        assert_eq!(out[1].sections, vec![Section::Watched]);
        assert_eq!(out[2].my_state, MyState::New);
    }

    #[test]
    fn my_review_found_even_with_12_other_reviewers() {
        let others: Vec<serde_json::Value> = (0..12)
            .map(|i| {
                json!({"author": {"login": format!("reviewer{i}")}, "state": "APPROVED",
                       "commit": {"oid": "head2"}, "submittedAt": "2026-12-01T11:00:00Z"})
            })
            .collect();
        let n = node(
            "A",
            1,
            "head2",
            json!({
                "latestReviews": {"nodes": others},
                "myReviews": {"nodes": [
                    {"state": "COMMENTED", "commit": {"oid": "head1"}, "submittedAt": "2026-12-01T09:00:00Z"}
                ]}
            }),
        );
        let out = map_inbox("me", "github.com", &[search("reviewedBy", vec![n])]).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].my_state, MyState::ChangedSinceReview);
        assert_eq!(out[0].sections, vec![Section::ChangesSinceReview]);
    }

    #[test]
    fn reviewed_unchanged_without_other_section_is_dropped() {
        let same = node("B", 2, "head1", review("me", "head1"));
        let out = map_inbox("me", "github.com", &[search("reviewedBy", vec![same])]).unwrap();
        assert!(out.is_empty());
    }

    #[test]
    fn bots_ci_and_decision() {
        assert!(is_bot(Some("Bot"), "dependabot"));
        assert!(is_bot(Some("User"), "renovate[bot]"));
        assert!(!is_bot(Some("User"), "alice"));
        assert_eq!(ci_state(Some("EXPECTED")), CiState::Pending);
        assert_eq!(ci_state(None), CiState::None);
        let n = node(
            "A",
            1,
            "h",
            json!({
                "author": {"login": "dependabot[bot]", "__typename": "Bot"},
                "reviewDecision": "CHANGES_REQUESTED",
                "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]}
            }),
        );
        let out = map_inbox("me", "github.com", &[search("watched0", vec![n])]).unwrap();
        assert!(out[0].author.is_bot);
        assert_eq!(out[0].ci_state, CiState::Failure);
        assert_eq!(out[0].review_decision, ReviewDecision::ChangesRequested);
    }

    #[test]
    fn people_alias_maps_to_the_people_section_not_watched() {
        let why = |g: &str| WatchedReason {
            group: g.into(),
            person: "Alice".into(),
            person_id: "U1".into(),
        };
        let reasons = HashMap::from([("people0".to_owned(), vec![why("A"), why("B")])]);
        let n = node("A", 1, "h", json!({}));
        let out = map_inbox_with_people(
            "me",
            "github.com",
            &[search("people0", vec![n.clone()])],
            &reasons,
        )
        .unwrap();
        assert_eq!(out[0].sections, vec![Section::WatchedAuthor]);
        assert_eq!(out[0].watched_by, vec![why("A"), why("B")]);
        // The same PR in a review-requested search: one row, both sections, reasons kept.
        let out = map_inbox_with_people(
            "me",
            "github.com",
            &[
                search(SEARCH_REVIEW_REQUESTED, vec![n.clone()]),
                search("people0", vec![n]),
            ],
            &reasons,
        )
        .unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].sections,
            vec![Section::ReviewRequested, Section::WatchedAuthor]
        );
        assert_eq!(out[0].watched_by.len(), 2);
        assert_eq!(search_name("people3"), SEARCH_PEOPLE_PREFIX);
        assert_eq!(search_name("watched3"), SEARCH_WATCHED_PREFIX);
    }

    #[test]
    fn deleted_author_is_ghost() {
        let n = node("A", 1, "h", json!({"author": null}));
        let out = map_inbox("me", "github.com", &[search("watched0", vec![n])]).unwrap();
        assert_eq!(out[0].author.login, "ghost");
        assert!(!out[0].author.is_bot);
    }
}
