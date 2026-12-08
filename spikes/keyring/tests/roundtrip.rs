//! Real round trip: each step is a separate OS process, so the value must
//! live in the OS store (not in memory). Dummy service/value only.
use std::process::Command;

fn kr(backend: &str, op: &str) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kr"))
        .args([backend, op])
        .output()
        .unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn round_trip(backend: &str) {
    let _ = kr(backend, "delete"); // clean slate
    let (ok, msg) = kr(backend, "get");
    assert!(!ok, "entry must not exist before set: {msg}");

    assert_eq!(kr(backend, "set"), (true, "OK set".into()));
    assert_eq!(kr(backend, "get"), (true, "OK value-matches".into())); // separate process
    assert_eq!(kr(backend, "delete"), (true, "OK deleted".into()));

    let (ok, msg) = kr(backend, "get");
    assert!(!ok, "entry must be gone after delete: {msg}");
}

#[test]
fn secret_service_round_trip_across_processes() {
    round_trip("secret-service");
}

#[test]
fn keyutils_round_trip_across_processes() {
    round_trip("keyutils");
}
