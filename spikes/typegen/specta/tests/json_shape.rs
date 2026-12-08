use chrono::{TimeZone, Utc};
use spike_typegen_specta::*;

#[test]
fn serde_json_matches_generated_shape() {
    let pr = PullRequest {
        number: 7,
        title: "t".into(),
        review_state: ReviewState::ChangesRequested { reason: "nit".into() },
        merged_at: None,
        updated_at: Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap(),
        labels: vec![Label { name: "bug".into(), color_hex: None }],
        author: "ian".into(),
    };
    let v = serde_json::to_value(&pr).unwrap();
    assert_eq!(v["reviewState"]["kind"], "changes_requested");
    assert_eq!(v["authorLogin"], "ian");
    assert_eq!(v["updatedAt"], "2026-01-02T03:04:05Z");

    let ts = render();
    println!("{ts}");
    assert!(ts.contains("authorLogin"));
    assert!(ts.contains("reviewState"));
}
