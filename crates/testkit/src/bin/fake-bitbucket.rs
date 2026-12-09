//! Fake Bitbucket for e2e runs. Usage: `fake-bitbucket [port]`.
//! Prints the API base URL (`http://127.0.0.1:<port>/2.0`) as the first stdout line, then
//! stays up until killed.

use prr_testkit::FakeBitbucket;

#[tokio::main]
async fn main() {
    let port: Option<u16> = match std::env::args().nth(1) {
        Some(p) => match p.parse() {
            Ok(p) => Some(p),
            Err(_) => {
                eprintln!("usage: fake-bitbucket [port]");
                std::process::exit(2);
            }
        },
        None => None,
    };
    let fake = match port {
        Some(p) => match FakeBitbucket::start_on(p).await {
            Ok(f) => f,
            Err(e) => {
                eprintln!("fake-bitbucket: {e}");
                std::process::exit(1);
            }
        },
        None => FakeBitbucket::start().await,
    };
    println!("{}", fake.base_url());
    // Keep the server (and its background thread) alive until killed.
    std::future::pending::<()>().await;
}
