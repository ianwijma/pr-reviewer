//! The built web UI, embedded from `ui-dist` (created by `pnpm -C web build`).

use prr_server::{Asset, AssetSource};
use rust_embed::RustEmbed;

// Path is relative to this crate's Cargo.toml. A missing folder is fine (Rust-only builds).
#[derive(RustEmbed)]
#[folder = "ui-dist"]
#[allow_missing = true]
struct Dist;

/// The line printed at start when the binary has no web UI inside, else `None`.
/// Without it the browser would open on a bare "not built" page and the cause would stay hidden.
pub fn missing_note(assets: &dyn AssetSource) -> Option<&'static str> {
    if assets.get("index.html").is_some() {
        return None;
    }
    Some(
        "this prr binary has no web UI built in, so the browser will show an error page. \
         Install a release build, or build the UI with `pnpm -C web install && pnpm -C web build` \
         and rebuild with `cargo build -p prr-cli`",
    )
}

/// [`AssetSource`] over the embedded `ui-dist` folder.
pub struct EmbeddedUi;

impl AssetSource for EmbeddedUi {
    fn get(&self, path: &str) -> Option<Asset> {
        let file = Dist::get(path)?;
        let etag = file
            .metadata
            .sha256_hash()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Some(Asset {
            mime: file.metadata.mimetype().to_owned(),
            bytes: file.data,
            etag,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::borrow::Cow;

    struct Fake(bool);
    impl AssetSource for Fake {
        fn get(&self, path: &str) -> Option<Asset> {
            (self.0 && path == "index.html").then(|| Asset {
                bytes: Cow::Borrowed(b"<html></html>"),
                mime: "text/html".into(),
                etag: "x".into(),
            })
        }
    }

    #[test]
    fn a_binary_without_the_ui_says_so() {
        let note = missing_note(&Fake(false)).expect("note");
        assert!(note.contains("no web UI") && note.contains("pnpm -C web build"));
        assert!(missing_note(&Fake(true)).is_none());
    }
}
