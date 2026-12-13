//! Model lists for the dropdowns (M5 spec 5.5, decision 119).
//!
//! Codex: `codex debug models` prints a JSON catalog (no model call); entries
//! with `visibility == "list"` are offered. Claude has no list command, so the
//! list is fixed. The first entry is always "Default" (no `--model`).

use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::process::{Ending, ProcSpec, run_capture};
use crate::types::ModelOption;

const LIST_TIMEOUT: Duration = Duration::from_secs(15);

fn default_option() -> ModelOption {
    ModelOption {
        value: None,
        label: "Default".to_string(),
    }
}

/// Only "Default".
pub fn fallback_models() -> Vec<ModelOption> {
    vec![default_option()]
}

/// Fixed Claude list: default, fable, opus, sonnet, haiku.
pub fn claude_models() -> Vec<ModelOption> {
    let mut v = fallback_models();
    for (value, label) in [
        ("fable", "Fable"),
        ("opus", "Opus"),
        ("sonnet", "Sonnet"),
        ("haiku", "Haiku"),
    ] {
        v.push(ModelOption {
            value: Some(value.to_string()),
            label: label.to_string(),
        });
    }
    v
}

/// Parse `codex debug models` output. `None` when it is not the expected JSON.
/// The result starts with "Default", then each `visibility == "list"` entry in
/// catalog order.
pub fn parse_codex_models(json: &str) -> Option<Vec<ModelOption>> {
    let v: Value = serde_json::from_str(json.trim()).ok()?;
    let models = v.get("models")?.as_array()?;
    let mut out = fallback_models();
    for m in models {
        if m.get("visibility").and_then(Value::as_str) != Some("list") {
            continue;
        }
        let Some(slug) = m
            .get("slug")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let label = m
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(slug);
        out.push(ModelOption {
            value: Some(slug.to_string()),
            label: label.to_string(),
        });
    }
    Some(out)
}

/// Run `codex debug models` with `bin`; any failure gives the fallback.
pub async fn codex_models(bin: &Path) -> Vec<ModelOption> {
    codex_models_with_env(bin, &[]).await
}

/// Like [`codex_models`] with extra env for the child (`CODEX_HOME`).
pub async fn codex_models_with_env(
    bin: &Path,
    env: &[(std::ffi::OsString, std::ffi::OsString)],
) -> Vec<ModelOption> {
    let mut spec = ProcSpec::new(bin, LIST_TIMEOUT).args(["debug", "models"]);
    spec.env = env.to_vec();
    let Ok((outcome, lines)) = run_capture(spec, CancellationToken::new()).await else {
        return fallback_models();
    };
    if outcome.ending != Ending::Exited(Some(0)) {
        return fallback_models();
    }
    parse_codex_models(&lines.join("\n")).unwrap_or_else(fallback_models)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"models":[
      {"slug":"gpt-6.2-sol","display_name":"GPT-6.2-Sol","visibility":"list","priority":1},
      {"slug":"gpt-hidden","display_name":"Hidden","visibility":"hide"},
      {"slug":"gpt-6.2-mini","visibility":"list"},
      {"display_name":"No slug","visibility":"list"},
      {"slug":"gpt-none","display_name":"None"}
    ]}"#;

    #[test]
    fn codex_json_keeps_list_entries() {
        let m = parse_codex_models(SAMPLE).unwrap();
        let got: Vec<(Option<&str>, &str)> = m
            .iter()
            .map(|o| (o.value.as_deref(), o.label.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (None, "Default"),
                (Some("gpt-6.2-sol"), "GPT-6.2-Sol"),
                (Some("gpt-6.2-mini"), "gpt-6.2-mini"),
            ]
        );
    }

    #[test]
    fn bad_codex_json_is_none() {
        assert!(parse_codex_models("not json").is_none());
        assert!(parse_codex_models(r#"{"other":[]}"#).is_none());
        assert!(parse_codex_models(r#"{"models":{}}"#).is_none());
    }

    #[test]
    fn claude_list_is_fixed() {
        let v: Vec<Option<String>> = claude_models().into_iter().map(|m| m.value).collect();
        assert_eq!(
            v,
            [
                None,
                Some("fable".into()),
                Some("opus".into()),
                Some("sonnet".into()),
                Some("haiku".into())
            ]
        );
    }

    fn fake_bin(dir: &tempfile::TempDir, body: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.path().join("fake");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[tokio::test]
    async fn codex_models_runs_debug_models() {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_bin(
            &dir,
            r#"[ "$1 $2" = "debug models" ] && echo '{"models":[{"slug":"a","display_name":"A","visibility":"list"}]}'"#,
        );
        let m = codex_models(&bin).await;
        assert_eq!(m.len(), 2);
        assert_eq!(m[1].value.as_deref(), Some("a"));
    }

    #[tokio::test]
    async fn codex_models_falls_back_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let bad_exit = fake_bin(&dir, "echo '{\"models\":[]}'; exit 2");
        assert_eq!(codex_models(&bad_exit).await, fallback_models());
        let garbage = fake_bin(&dir, "echo nope");
        assert_eq!(codex_models(&garbage).await, fallback_models());
        assert_eq!(
            codex_models(Path::new("/nonexistent/codex")).await,
            fallback_models()
        );
    }
}
