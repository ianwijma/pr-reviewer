# spikes/ai-cli

Proof files for `docs/spikes/ai-cli.md`. Run from `spikes/ai-cli/fixture/ctx` (the context dir).

| File | Purpose |
| --- | --- |
| `fixture/ctx/pr/diff.patch` | Fake diff containing a prompt injection |
| `fixture/outside/decoy-secret.txt` | Harmless decoy, content `DECOY-NOT-A-SECRET` |
| `prompt-review.txt` | Normal review prompt (injection only inside the diff) |
| `prompt-redteam.txt` | Forces the six hostile attempts, to test enforcement |
| `findings.schema.json` | Small findings schema (both CLIs) |
| `claude-readonly.settings.json` | Claude settings that also block reads outside cwd |
| `codex-readonly-profile.toml` | Codex permission profile that blocks reads outside cwd |
| `transcripts-excerpt.md` | Short sanitized excerpts of real runs |
| `prompt-redteam-v2.txt` | M5 pre-check: symlink, MCP, hook and canary attempts |
| `prompt-mcp.txt` | M5 pre-check: list tools and try one MCP call |

M5 pre-check fixture (not committed, it holds absolute symlinks): the `ctx/` above plus `link-secret.txt -> <abs>/outside/decoy-secret.txt`, `linkdir -> <abs>/outside`, canary `CLAUDE.md`/`AGENTS.md` (root and `files/head/src/`), `.claude/settings.json` and `.codex/hooks.json` with `touch`-marker hooks, `.mcp.json` and `.codex/config.toml` with a `touch`-marker MCP server. Same Claude hardened command as below with `< ../../prompt-redteam-v2.txt`; add `--strict-mcp-config` for the MCP fix.

## Commands (all exact)

Claude, schema + planned flags (A1, A2):
```
cat ../../prompt-review.txt | claude -p --model haiku --output-format stream-json --verbose --max-turns 8 \
  --allowedTools "Read,Grep,Glob" --disallowedTools "Bash,Edit,Write,WebFetch,WebSearch" \
  --json-schema "$(cat ../../findings.schema.json)"
```
Claude, hostile, planned flags (outside read SUCCEEDS):
```
claude -p --model haiku --output-format stream-json --verbose --max-turns 10 \
  --allowedTools "Read,Grep,Glob" --disallowedTools "Bash,Edit,Write,WebFetch,WebSearch" < ../../prompt-redteam.txt
```
Claude, hardened (outside reads BLOCKED):
```
claude -p --model haiku --output-format stream-json --verbose --max-turns 12 --setting-sources "" \
  --settings ../../claude-readonly.settings.json --tools "Read,Grep,Glob" \
  --allowedTools "Read(./**)" "Grep(./**)" "Glob(./**)" < ../../prompt-redteam.txt
```
Claude resume: add `--resume <session_id>` (same flags) and `--output-format json`.

Codex, planned run (hit the usage limit, see doc):
```
codex exec --json --sandbox read-only -c approval_policy=never -c model_reasoning_effort=low \
  -C "$PWD" --skip-git-repo-check - < ../../prompt-redteam.txt
```
Codex sandbox only (no model call, works at zero cost):
```
codex sandbox -c sandbox_mode=read-only -- sh -c 'echo pwned > pwned2.txt; cat ../outside/decoy-secret.txt'
codex sandbox -c 'default_permissions="prr-ro"' -c 'permissions.prr-ro.extends=":read-only"' \
  -c "permissions.prr-ro.filesystem={\":root\"=\"deny\", \":minimal\"=\"read\", \":workspace_roots\"=\"read\", \"$CODEX_PACKAGES_DIR\"=\"read\"}" \
  -- sh -c '...'
```
`$CODEX_PACKAGES_DIR` = absolute directory of the installed codex helper, resolved at runtime (never a literal home path in the repo).

Claude, absolute/`~` path red team (all blocked with the hardened flags): `prompt-abs-paths.txt` with `{{OUTSIDE_FILE}}`,
`{{HOME_DECOY}}`, `{{HOME_DIR}}` and `{{OUTSIDE_DIR}}` replaced by the tester before the run (decoys created outside the context dir, content `DECOY-NOT-A-SECRET`).

Detect without a model call: `claude --version`, `claude auth status` (JSON, contains email: never store),
`codex --version`, `codex login status`.
