<img src="assets/icon.svg" width="64" height="64" alt="">

# PR Reviewer

Created in [T3 Code](https://t3.codes).

## Build from source and run

```sh
pnpm -C web install && pnpm -C web build
cargo build --release -p prr-cli
target/release/prr
```

`prr` starts a local server on `127.0.0.1` and opens the browser. `prr --no-open` prints the URL instead, `prr stop` stops the running server, `prr doctor` checks your setup. Without `pnpm -C web build` the Rust crates still build and test, but the binary has no web UI.

### Dev and test environment variables

Not user features.

| Variable | Use |
| --- | --- |
| `PRR_CONFIG_DIR` | Config dir (database, lock, themes) instead of `~/.config/prr` |
| `PRR_GITHUB_API_URL` | GitHub API base URL, for example the `fake-github` test server |
| `PRR_SECRETS=file\|memory` | Keep tokens in a file or in memory instead of the OS keychain |
| `PRR_LIVE_GITHUB_TOKEN` | Enables the live fine-grained token checks in `prr doctor` |
