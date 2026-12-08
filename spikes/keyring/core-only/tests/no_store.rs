//! keyring-core without a store crate: no silent mock any more. The first
//! call fails loudly with NoDefaultStore.
use keyring_core::{Entry, Error};

#[test]
fn v4_core_without_store_fails_loudly() {
    let err = Entry::new("prr-spike-dummy-service", "dummy-user").err().expect("must fail");
    println!("Entry::new without store -> {err:?}");
    assert!(matches!(err, Error::NoDefaultStore));
}
