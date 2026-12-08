use jiff::Timestamp;
use spike_typegen_ts_rs::*;

fn sample() -> PullRequest {
    PullRequest {
        // Above 2^32 and above 2^53: would not survive u32 or JSON.parse as number.
        id: 9_007_199_254_740_993u64.to_string(),
        local_seq: 42,
        number: 7,
        title: "t".into(),
        review_state: ReviewState::ChangesRequested { reason: "nit".into() },
        merged_at: None,
        updated_at: "2026-01-02T03:04:05Z".parse::<Timestamp>().unwrap(),
        labels: vec![Label { name: "bug".into(), color_hex: None }],
        author: "ian".into(),
    }
}

/// The JSON that serde really produces must match the generated .ts.
#[test]
fn serde_json_matches_generated_shape() {
    let v = serde_json::to_value(sample()).unwrap();
    assert_eq!(v["reviewState"]["kind"], "changes_requested");
    assert_eq!(v["authorLogin"], "ian");
    assert!(v["mergedAt"].is_null());
}

/// Forge id is a JSON string (exact, no precision loss); timestamp is an
/// RFC 3339 string; the local counter is a JSON number.
#[test]
fn id_is_string_and_timestamp_is_rfc3339() {
    let json = serde_json::to_string(&sample()).unwrap();
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["id"], serde_json::json!("9007199254740993"));
    assert!(v["id"].is_string());
    assert_eq!(v["updatedAt"], "2026-01-02T03:04:05Z");
    assert!(v["localSeq"].is_number());
    // Round trip keeps the instant.
    let back: PullRequest = serde_json::from_str(&json).unwrap();
    assert_eq!(back.updated_at, sample().updated_at);
}
