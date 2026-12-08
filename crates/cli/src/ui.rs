//! The built web UI, embedded from `ui-dist` (created by `pnpm -C web build`).

use prr_server::{Asset, AssetSource};
use rust_embed::RustEmbed;

// Path is relative to this crate's Cargo.toml. A missing folder is fine (Rust-only builds).
#[derive(RustEmbed)]
#[folder = "ui-dist"]
#[allow_missing = true]
struct Dist;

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
