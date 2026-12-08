//! keyring 3.x without platform features: set() succeeds (silently, into a
//! mock), but nothing reaches an OS store, so a second Entry (as a second
//! process would use) cannot read the value back.
use keyring::Entry;

#[test]
fn v3_without_features_silently_uses_mock() {
    let a = Entry::new("prr-spike-dummy-service-v3", "dummy-user").unwrap();
    // No error from set: this is the silent part.
    a.set_password("dummy-secret-not-real").unwrap();
    // Same Entry object sees its own value (mock keeps it in memory).
    assert_eq!(a.get_password().unwrap(), "dummy-secret-not-real");

    // A fresh Entry for the same service/user (like a new process) finds nothing.
    let b = Entry::new("prr-spike-dummy-service-v3", "dummy-user").unwrap();
    let err = b.get_password().unwrap_err();
    println!("second Entry get_password -> {err:?}");
    assert!(matches!(err, keyring::Error::NoEntry));
}
