//! Fake `claude` CLI for tests. See `prr_testkit::ai` for the environment.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(prr_testkit::ai::run(prr_testkit::ai::Engine::Claude, args));
}
