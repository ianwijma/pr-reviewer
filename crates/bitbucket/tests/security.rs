//! Plan 4.9 "token theft": the token never follows a redirect to another host.

use std::sync::Arc;

use httpmock::{Method::GET, MockServer};
use prr_bitbucket::{BitbucketClient, NoSleepClock};
use prr_testkit::bitbucket::{EMAIL, VALID_TOKEN};

#[tokio::test]
async fn basic_auth_is_not_sent_to_another_host_after_a_redirect() {
    let api = MockServer::start_async().await;
    let other = MockServer::start_async().await;
    let first = api
        .mock_async(|when, then| {
            when.method(GET)
                .path("/probe")
                .header_exists("authorization");
            then.status(302).header("location", other.url("/landing"));
        })
        .await;
    let with_auth = other
        .mock_async(|when, then| {
            when.method(GET)
                .path("/landing")
                .header_exists("authorization");
            then.status(200).body("{}");
        })
        .await;
    let without_auth = other
        .mock_async(|when, then| {
            when.method(GET).path("/landing");
            then.status(200).body("{}");
        })
        .await;

    let clock = Arc::new(NoSleepClock::default());
    let client =
        BitbucketClient::with_clock(Some(&api.base_url()), EMAIL, VALID_TOKEN, clock).unwrap();
    let _ = client.get_json("/probe").await;

    first.assert_calls_async(1).await;
    assert_eq!(
        with_auth.calls_async().await,
        0,
        "the Authorization header followed a redirect to another host"
    );
    assert!(
        without_auth.calls_async().await >= 1,
        "redirect not followed"
    );
}
