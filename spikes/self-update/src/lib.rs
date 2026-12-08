//! Compile-and-configure proof only. Nothing here downloads or replaces a binary.
use self_update::backends::github::Update;

/// How `prr self-update` would be configured. Not called by any test with network access.
pub fn build_updater(
    current_version: &str,
    token: Option<String>,
) -> Result<Update, self_update::errors::Error> {
    let mut b = Update::configure();
    b.repo_owner("example-owner") // placeholder, real repo decided later
        .repo_name("prr")
        .bin_name("prr")
        .current_version(current_version)
        // Asset chosen by target triple in its name, e.g. prr-x86_64-unknown-linux-gnu.tar.gz
        .target(self_update::get_target())
        // Expected digest from the release's SHA256SUMS asset ...
        .checksum_from_asset("SHA256SUMS")
        // ... and/or the digest GitHub publishes per asset.
        .verify_release_digest(true)
        .show_download_progress(false)
        .no_confirm(true);
    if let Some(t) = token {
        b.auth_token(t); // private repo, or higher rate limit
    }
    b.build()
}
