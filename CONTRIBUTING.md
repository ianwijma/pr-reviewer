# Contributing

Thanks for helping. Read this first, it is short.

## Toolchains

| Part | Tool |
| --- | --- |
| Rust | The version in `rust-toolchain.toml` (stable, with clippy and rustfmt). `rustup` installs it |
| Web | Node 22 and pnpm 10 |

## Build order

Web first, then Rust. The binary embeds the built UI.

```sh
pnpm -C web install --frozen-lockfile
pnpm -C web build
cargo build -p prr-cli
```

Without the web build the Rust crates still build and test, but the binary has no UI.

## Checks

CI (`.github/workflows/ci.yml`) runs these. Run the ones that match your change.

| Job | Commands |
| --- | --- |
| rust | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `bash scripts/check-types.sh` |
| deny | `cargo deny` (licences, advisories) |
| web | `pnpm -C web build`, `pnpm -C web audit --prod --audit-level high`, `pnpm -C web test`, `bash scripts/check-npm-licenses.sh` |
| binary | release build, `prr theme check web/public/themes/*.css`, smoke test |
| e2e | Playwright against fake forges (`pnpm -C web exec playwright test`) |
| hooks | `bash scripts/check-hooks-app.sh` |
| shellcheck | `shellcheck install.sh scripts/release/*.sh`, version script tests, `bash scripts/release/test-install.sh` |
| themes | `bash scripts/check-themes-app.sh` (full theme matrix; see below) |

## Themes

Themes are CSS files in `web/public/themes/`. Guide: `docs/designs/THEMING.md`.

- Target only the stable `data-prr` hooks (plus `data-ui`, `data-text`, state attributes and tokens). No classes, tags or ids.
- A change to the UI structure or to a hook updates all 11 themes in the same change.
- Run `scripts/check-themes-app.sh` (needs `npm ci --prefix docs/designs/themes/tools`). It checks every theme, light and dark, on every screen.
- Run `prr theme check <file>.css` on a theme you edit.
- Themes ship no vendor logos, fonts or images.
- Visual changes: show before and after images, light and dark.

## Specs and decisions

| Where | What |
| --- | --- |
| `docs/plan.md` | The plan |
| `docs/decisions.md` | Numbered decisions. Do not change a decision, add a new one |
| `docs/specs/` | One spec per milestone |
| `docs/open-questions.md` | Open choices |

Product choices that are not decided go in a question, not in code.

## Licence of contributions

prr is [AGPL-3.0](LICENSE). By sending a contribution you agree that it is licensed under the AGPL-3.0, the same as the rest of the project.
