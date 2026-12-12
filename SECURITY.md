# Security

## Report a vulnerability

Use GitHub private vulnerability reporting: on the repository, open **Security** > **Report a vulnerability**. Please do not open a public issue or post details in public. There is no email address for reports.

Include what you did, what you expected and what happened. A proof of concept helps.

## Supported versions

Only the latest release gets fixes. Update with `prr update`.

## Threat model

prr runs on your machine and listens on `127.0.0.1`. It reads PR content from the forges, which can be written by strangers. Summary of how each threat is handled:

| Threat | Handling |
| --- | --- |
| Token theft | OS keychain. Tokens stay in the server process. Never sent to the browser, the AI process or logs. Error messages are redacted |
| Other local sites calling the server (CSRF, DNS rebinding) | Loopback bind only, random port, random session token in the opened URL, then an `HttpOnly` `SameSite=Strict` cookie. `Host` and `Origin` are checked on every request. No CORS |
| Prompt injection from PR text or code | PR content is fenced and labelled untrusted. AI runs read-only in a sandboxed dir, without network tools or forge tokens. Output is validated data, never commands |
| AI posting by itself | No code path from AI output to a forge write. Writes need a user gesture. Bulk writes need a confirm screen |
| XSS from PR markdown | Sanitized rendering, safe links, no inline scripts. Diff text is always escaped |
| Running untrusted code | prr never builds, tests or runs code from a PR. Checkouts have git hooks disabled |
| Secrets in diffs sent to AI | Code goes only to your own AI CLI. Obvious secret patterns are masked in the context |
| Outside contributors and forks | Same read-only rules. The UI marks external contributors |
| Local data | Database in the config dir with `0600`. It holds no tokens |
| Data leaving the machine | No telemetry. Network goes to the forges, your git remotes, your own AI CLI and, for updates, `github.com` releases (no token, no user data, off switch in Settings > Data) |
| Tampered update | The download is checked against the release `SHA256SUMS`. Binaries are not code-signed |

Out of scope: an attacker who already runs code as your user, and the behaviour of the AI CLIs themselves.
