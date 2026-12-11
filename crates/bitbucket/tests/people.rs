//! Watched people on Bitbucket (M6b): free match, per-person poll, schedule, tolerated errors,
//! members search and the add check. `BitbucketAdapter` against `FakeBitbucket`.

use std::sync::Arc;
use std::time::Duration;

use prr_bitbucket::{BitbucketAdapter, BitbucketClient, NoSleepClock};
use prr_core::model::{PrSummary, Section};
use prr_forge::{ForgeAdapter, ForgeError, InboxQuery, WatchedPersonRef};
use prr_testkit::FakeBitbucket;
use prr_testkit::bitbucket::{EMAIL, VALID_TOKEN, VIEWER_ACCOUNT_ID, WORKSPACE};

const ALICE_UUID: &str = "{11111111-aaaa-4bbb-8ccc-000000000002}";
const ALICE_ACCOUNT: &str = "712020:11111111-aaaa-4bbb-8ccc-000000000002";
const BOB_UUID: &str = "{11111111-aaaa-4bbb-8ccc-000000000003}";
const BOB_ACCOUNT: &str = "712020:11111111-aaaa-4bbb-8ccc-000000000003";

const API1: &str = "bitbucket:bitbucket.org/prr-sandbox/api#1";
const API2: &str = "bitbucket:bitbucket.org/prr-sandbox/api#2";
const API3: &str = "bitbucket:bitbucket.org/prr-sandbox/api#3";

async fn setup() -> (FakeBitbucket, BitbucketAdapter, Arc<NoSleepClock>) {
    let fake = FakeBitbucket::start().await;
    let clock = Arc::new(NoSleepClock::default());
    let client =
        BitbucketClient::with_clock(Some(&fake.base_url()), EMAIL, VALID_TOKEN, clock.clone())
            .unwrap();
    (fake, BitbucketAdapter::new(client), clock)
}

/// Per-author calls made for watched people (the viewer's own "my PRs" call left out).
fn person_calls(fake: &FakeBitbucket) -> Vec<String> {
    fake.author_calls()
        .into_iter()
        .filter(|id| id != VIEWER_ACCOUNT_ID)
        .collect()
}

fn person(uuid: &str, account: &str, group: &str, name: &str) -> WatchedPersonRef {
    WatchedPersonRef {
        user_id: uuid.into(),
        login: account.into(),
        group: group.into(),
        person: name.into(),
    }
}

fn alice(group: &str) -> WatchedPersonRef {
    person(ALICE_UUID, ALICE_ACCOUNT, group, "Alice Author")
}

fn bob(group: &str) -> WatchedPersonRef {
    person(BOB_UUID, BOB_ACCOUNT, group, "Bob Builder")
}

fn repos(names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|r| (WORKSPACE.to_owned(), (*r).to_owned()))
        .collect()
}

fn by_key<'a>(prs: &'a [PrSummary], key: &str) -> &'a PrSummary {
    prs.iter()
        .find(|p| p.pr_key == key)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn people_rows(prs: &[PrSummary]) -> Vec<&str> {
    let mut keys: Vec<&str> = prs
        .iter()
        .filter(|p| p.sections.contains(&Section::WatchedAuthor))
        .map(|p| p.pr_key.as_str())
        .collect();
    keys.sort_unstable();
    keys
}

#[tokio::test]
async fn free_match_in_a_watched_repo_and_one_row_per_pr() {
    let (fake, a, _) = setup().await;
    let page = a
        .list_inbox(InboxQuery {
            watched: repos(&["api", "web"]),
            people: vec![alice("Team A"), alice("Team B")],
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    // Alice's two open PRs, no others (api#3 is Bob's, web#1 is the viewer's).
    assert_eq!(people_rows(&page.prs), vec![API1, API2]);
    assert_eq!(page.prs.iter().filter(|p| p.pr_key == API1).count(), 1);
    // api#1 asks the viewer for review: both sections on the one row, plus the repo watch.
    let api1 = by_key(&page.prs, API1);
    assert_eq!(
        api1.sections,
        vec![
            Section::ReviewRequested,
            Section::Watched,
            Section::WatchedAuthor
        ]
    );
    let groups: Vec<&str> = api1.watched_by.iter().map(|r| r.group.as_str()).collect();
    assert_eq!(groups, vec!["Team A", "Team B"]);
    assert_eq!(api1.watched_by[0].person, "Alice Author");
    assert_eq!(api1.watched_by[0].person_id, ALICE_UUID);
    // The draft of a watched person shows too (decision 163).
    assert!(by_key(&page.prs, API2).draft);
    assert!(
        by_key(&page.prs, "bitbucket:bitbucket.org/prr-sandbox/web#1")
            .watched_by
            .is_empty()
    );
    // One person, one workspace: one extra call, with the braced UUID encoded.
    assert_eq!(person_calls(&fake), vec![ALICE_UUID.to_owned()]);
    assert!(page.kept_people.is_empty());
}

#[tokio::test]
async fn per_person_poll_finds_prs_in_repos_that_are_not_watched() {
    let (fake, a, _) = setup().await;
    // Only `web` is watched, so api#3 (Bob) can only come from his own call.
    let page = a
        .list_inbox(InboxQuery {
            watched: repos(&["web"]),
            people: vec![bob("Team A")],
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(people_rows(&page.prs), vec![API3]);
    let api3 = by_key(&page.prs, API3);
    // The viewer is a reviewer there, but the repo is not watched: People only (decision 165).
    assert_eq!(api3.sections, vec![Section::WatchedAuthor]);
    assert_eq!(api3.watched_by.len(), 1);
    assert_eq!(person_calls(&fake), vec![BOB_UUID.to_owned()]);
}

#[tokio::test]
async fn a_person_is_polled_every_ten_minutes_and_keeps_rows_in_between() {
    let (fake, a, clock) = setup().await;
    let q = || InboxQuery {
        watched: repos(&["web"]),
        people: vec![bob("Team A")],
        ..InboxQuery::default()
    };
    a.list_inbox(q()).await.unwrap();
    assert_eq!(person_calls(&fake).len(), 1);

    // Not due: no call; the caller is told to keep the person's previous rows.
    clock.advance(Duration::from_secs(9 * 60));
    let page = a.list_inbox(q()).await.unwrap();
    assert_eq!(person_calls(&fake).len(), 1);
    assert_eq!(
        page.kept_people,
        vec![(WORKSPACE.to_owned(), BOB_UUID.to_owned())]
    );
    assert!(people_rows(&page.prs).is_empty());

    // Due again.
    clock.advance(Duration::from_secs(60));
    let page = a.list_inbox(q()).await.unwrap();
    assert_eq!(person_calls(&fake).len(), 2);
    assert!(page.kept_people.is_empty());
    assert_eq!(people_rows(&page.prs), vec![API3]);
}

#[tokio::test]
async fn a_person_is_followed_over_several_pages() {
    let (fake, a, _) = setup().await;
    // Alice has two open PRs; one per page makes two calls for her.
    fake.set_author_page_cap(Some(1));
    let page = a
        .list_inbox(InboxQuery {
            watched: repos(&["web"]),
            people: vec![alice("Team A")],
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(people_rows(&page.prs), vec![API1, API2]);
    assert_eq!(person_calls(&fake).len(), 2);
}

#[tokio::test]
async fn every_workspace_with_a_watched_repo_is_polled() {
    let (fake, a, _) = setup().await;
    let mut watched = repos(&["web"]);
    watched.push(("other-ws".to_owned(), "x".to_owned()));
    let page = a
        .list_inbox(InboxQuery {
            watched,
            people: vec![alice("Team A")],
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    let mut ws = fake.author_call_workspaces();
    ws.sort();
    // The viewer's own "my PRs" call also uses the author path, in the viewer's workspaces.
    assert!(ws.contains(&"other-ws".to_owned()), "{ws:?}");
    assert!(ws.contains(&WORKSPACE.to_owned()), "{ws:?}");
    assert_eq!(people_rows(&page.prs), vec![API1, API2]);
}

#[tokio::test]
async fn a_person_who_always_fails_waits_the_normal_ten_minutes() {
    for status in [403, 404] {
        let (fake, a, clock) = setup().await;
        let q = || InboxQuery {
            watched: repos(&["web"]),
            people: vec![bob("Team A")],
            ..InboxQuery::default()
        };
        fake.fail_author_calls(BOB_UUID, Some(status));
        a.list_inbox(q()).await.unwrap();
        assert_eq!(person_calls(&fake).len(), 1);
        // A minute later: still marked as polled, no refetch (it would eat the hourly budget).
        clock.advance(Duration::from_secs(60));
        let page = a.list_inbox(q()).await.unwrap();
        assert_eq!(person_calls(&fake).len(), 1, "status {status}");
        assert_eq!(page.kept_people.len(), 1);
        // After ten minutes he is tried again, and recovers.
        fake.fail_author_calls(BOB_UUID, None);
        clock.advance(Duration::from_secs(9 * 60));
        let page = a.list_inbox(q()).await.unwrap();
        assert_eq!(person_calls(&fake).len(), 2);
        assert_eq!(people_rows(&page.prs), vec![API3]);
    }
}

#[tokio::test]
async fn a_person_cut_off_by_the_rate_limit_is_not_marked_as_polled() {
    let (fake, a, clock) = setup().await;
    let q = || InboxQuery {
        watched: repos(&["web"]),
        people: vec![bob("Team A")],
        ..InboxQuery::default()
    };
    // Only Bob's own call is limited: the repo and viewer calls succeed, so `people::poll` runs.
    fake.rate_limit_author_calls(BOB_UUID, Some(Some(1)));
    assert!(a.list_inbox(q()).await.is_err());
    assert_eq!(person_calls(&fake).len(), 1, "Bob was never called");
    fake.rate_limit_author_calls(BOB_UUID, None);
    // Once the client's backoff is over (well inside ten minutes), he is polled at once.
    clock.advance(Duration::from_secs(6 * 60));
    let page = a.list_inbox(q()).await.unwrap();
    assert_eq!(people_rows(&page.prs), vec![API3]);
}

#[tokio::test]
async fn people_calls_stay_within_a_quarter_of_the_spare_budget_per_hour() {
    let (fake, a, clock) = setup().await;
    // Far more people than the share allows (900 bucket: 765 spare, a quarter is 191).
    let people: Vec<WatchedPersonRef> = (0..400)
        .map(|i| {
            let id = format!("{{00000000-0000-4000-8000-{i:012}}}");
            person(&id, &id, "Team A", "Nobody")
        })
        .collect();
    let q = || InboxQuery {
        watched: repos(&["web"]),
        people: people.clone(),
        ..InboxQuery::default()
    };
    // A cycle every minute for 50 minutes: the hour budget, not the cycle, is the limit.
    for _ in 0..50 {
        a.list_inbox(q()).await.unwrap();
        clock.advance(Duration::from_secs(60));
    }
    let n = person_calls(&fake).len();
    assert!(n > 100, "polled too little: {n}");
    assert!(n <= 191, "over the hourly share: {n}");
}

#[tokio::test]
async fn errors_for_one_person_skip_that_person_and_never_fail_the_inbox() {
    for status in [401, 403, 404] {
        let (fake, a, _) = setup().await;
        fake.fail_author_calls(BOB_UUID, Some(status));
        let page = a
            .list_inbox(InboxQuery {
                watched: repos(&["web"]),
                people: vec![bob("Team A"), alice("Team A")],
                ..InboxQuery::default()
            })
            .await
            .unwrap_or_else(|e| panic!("{status} failed the inbox: {e}"));
        // Alice still arrives; Bob is skipped and reported as kept.
        assert_eq!(people_rows(&page.prs), vec![API1, API2], "status {status}");
        assert_eq!(
            page.kept_people,
            vec![(WORKSPACE.to_owned(), BOB_UUID.to_owned())]
        );
        assert!(page.warnings.iter().any(|w| w.contains("person skipped")));
        assert!(page.failed_sections.is_empty());
    }
}

#[tokio::test]
async fn rate_limit_stays_fatal() {
    let (fake, a, _) = setup().await;
    fake.rate_limit(Some(1));
    let err = a
        .list_inbox(InboxQuery {
            watched: repos(&["web"]),
            people: vec![bob("Team A")],
            ..InboxQuery::default()
        })
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        ForgeError::RateLimited { .. } | ForgeError::Offline
    ));
}

#[tokio::test]
async fn without_people_nothing_extra_is_called() {
    let (fake, a, _) = setup().await;
    let page = a
        .list_inbox(InboxQuery {
            watched: repos(&["api", "web"]),
            ..InboxQuery::default()
        })
        .await
        .unwrap();
    assert!(person_calls(&fake).is_empty());
    assert!(people_rows(&page.prs).is_empty());
}

#[tokio::test]
async fn members_search_matches_names_and_is_cached() {
    let (fake, a, clock) = setup().await;
    let found = a.search_people(WORKSPACE, "ali").await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].user_id, ALICE_UUID);
    assert_eq!(found[0].login, ALICE_ACCOUNT);
    assert_eq!(found[0].display_name.as_deref(), Some("Alice Author"));
    assert!(found[0].avatar_url.as_deref().unwrap().contains("alice"));
    // A second search within the hour reads the cache.
    assert_eq!(
        a.search_people(WORKSPACE, "BUILDER").await.unwrap().len(),
        1
    );
    assert_eq!(a.search_people(WORKSPACE, "").await.unwrap().len(), 4);
    assert_eq!(fake.members_calls(), 1);
    clock.advance(Duration::from_secs(61 * 60));
    a.search_people(WORKSPACE, "ali").await.unwrap();
    assert_eq!(fake.members_calls(), 2);
    // The nickname matches too (not only the display name).
    let nick = a.search_people(WORKSPACE, "-checker").await.unwrap();
    assert_eq!(nick.len(), 1);
    assert_eq!(nick[0].display_name.as_deref(), Some("Carol Checker"));
}

#[tokio::test]
async fn add_check_resolves_uuid_and_account_id_and_rejects_unknown() {
    let (_f, a, _) = setup().await;
    let by_uuid = a.resolve_person(BOB_UUID).await.unwrap();
    assert_eq!(by_uuid.user_id, BOB_UUID);
    assert_eq!(by_uuid.login, BOB_ACCOUNT);
    let by_account = a.resolve_person(BOB_ACCOUNT).await.unwrap();
    assert_eq!(by_account, by_uuid);
    assert!(matches!(
        a.resolve_person("{00000000-0000-0000-0000-000000000000}")
            .await,
        Err(ForgeError::NotFound)
    ));
}
