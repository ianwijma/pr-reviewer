use self_update::update::{Release, ReleaseAsset};
use self_update::update::UpdateConfig;
use self_update::Checksum;

#[test]
fn updater_builds_with_github_backend_config() {
    let u = spike_self_update::build_updater("0.1.0", Some("dummy-token".into())).unwrap();
    assert_eq!(u.bin_name(), "prr");
    assert_eq!(u.current_version(), "0.1.0");
    assert_eq!(u.target(), self_update::get_target());
}

#[test]
fn asset_matching_picks_by_target_triple_in_name() {
    let mut b = Release::builder();
    b.version("0.2.0");
    for n in [
        "prr-0.2.0-x86_64-unknown-linux-gnu.tar.gz",
        "prr-0.2.0-aarch64-unknown-linux-gnu.tar.gz",
        "prr-0.2.0-x86_64-apple-darwin.tar.gz",
        "prr-0.2.0-aarch64-apple-darwin.tar.gz",
        "SHA256SUMS",
    ] {
        b.asset(ReleaseAsset::new(n, format!("https://example.invalid/{n}")));
    }
    let rel = b.build().unwrap();

    let linux = rel.asset_for("x86_64-unknown-linux-gnu", None).unwrap();
    assert_eq!(linux.name(), "prr-0.2.0-x86_64-unknown-linux-gnu.tar.gz");
    let mac = rel.asset_for("aarch64-apple-darwin", None).unwrap();
    assert_eq!(mac.name(), "prr-0.2.0-aarch64-apple-darwin.tar.gz");
    assert!(rel.asset_for("riscv64gc-unknown-linux-gnu", None).is_none());
}

#[test]
fn checksum_digest_parsing() {
    let c = Checksum::parse_digest(
        "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
    )
    .unwrap();
    assert!(matches!(c, Checksum::Sha256(_)));
    assert!(Checksum::parse_digest("md5:abc").is_err());
}
