//! prr server: axum app pieces. Foundation, routes and security land in later tasks.

pub mod assets;

pub use assets::{Asset, AssetSource, static_router};
