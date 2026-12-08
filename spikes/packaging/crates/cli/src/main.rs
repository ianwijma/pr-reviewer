use axum::{
    http::{header, StatusCode, Uri},
    response::{IntoResponse, Response},
    Router,
};
use rust_embed::RustEmbed;

// Path is relative to this crate's Cargo.toml directory (CARGO_MANIFEST_DIR).
#[derive(RustEmbed)]
#[folder = "ui-dist"]
#[allow_missing = true]
struct Ui;

fn file_response(path: &str) -> Option<Response> {
    let file = Ui::get(path)?;
    let mime = file.metadata.mimetype().to_string();
    Some(([(header::CONTENT_TYPE, mime)], file.data.into_owned()).into_response())
}

async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    if let Some(r) = file_response(path) {
        return r;
    }
    // Paths with an extension that are missing are real 404s; others are SPA routes.
    if path.rsplit('/').next().is_some_and(|s| s.contains('.')) {
        return StatusCode::NOT_FOUND.into_response();
    }
    file_response("index.html").unwrap_or_else(|| StatusCode::NOT_FOUND.into_response())
}

#[tokio::main]
async fn main() {
    println!("{}", prr_spike_core::hello());
    let app = Router::new().fallback(serve);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    println!("listening on http://{}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}
