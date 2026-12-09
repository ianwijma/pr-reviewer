//! Fake GitHub for e2e runs. Usage: `fake-github [port]`.
//! Prints `http://127.0.0.1:<port>` as the first stdout line, then stays up
//! until killed.

use prr_testkit::FakeGitHub;

#[tokio::main]
async fn main() {
    let port: Option<u16> = match std::env::args().nth(1) {
        Some(p) => match p.parse() {
            Ok(p) => Some(p),
            Err(_) => {
                eprintln!("usage: fake-github [port]");
                std::process::exit(2);
            }
        },
        None => None,
    };
    let fake = match port {
        Some(p) => match FakeGitHub::start_on(p).await {
            Ok(f) => f,
            Err(e) => {
                eprintln!("fake-github: {e}");
                std::process::exit(1);
            }
        },
        None => FakeGitHub::start_canned().await,
    };
    println!("{}", fake.base_url());
    // Keep the server (and its background thread) alive until killed.
    std::future::pending::<()>().await;
}
