//! Disclosure note appended to everything prr posts (plan 4.8, decisions 8, 10).
//! Applied server side, at the single choke point before a forge write.

pub const DISCLOSURE_NOTE: &str = "_Posted with prr · AI-assisted review_";

/// Separator plus note, appended after the body.
pub fn footer() -> String {
    format!("\n\n---\n{DISCLOSURE_NOTE}")
}

/// Trim trailing whitespace and add the footer unless the body already ends with it.
pub fn append(body: &str) -> String {
    let trimmed = body.trim_end();
    if trimmed.ends_with(DISCLOSURE_NOTE) {
        return trimmed.to_owned();
    }
    format!("{trimmed}{}", footer())
}

/// Remove a trailing footer (used when editing a posted comment).
pub fn strip(body: &str) -> String {
    let trimmed = body.trim_end();
    match trimmed.strip_suffix(DISCLOSURE_NOTE) {
        Some(rest) => {
            let rest = rest.trim_end();
            rest.strip_suffix("---")
                .unwrap_or(rest)
                .trim_end()
                .to_owned()
        }
        None => trimmed.to_owned(),
    }
}

/// Whether the body carries a prr disclosure.
pub fn has(body: &str) -> bool {
    body.contains("Posted with prr")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_adds_footer_and_trims() {
        assert_eq!(
            append("Nice.  \n\n"),
            format!("Nice.\n\n---\n{DISCLOSURE_NOTE}")
        );
    }

    #[test]
    fn append_is_idempotent() {
        let once = append("Nice.");
        assert_eq!(append(&once), once);
        assert_eq!(append(&format!("{once}\n")), once);
    }

    #[test]
    fn strip_round_trips() {
        assert_eq!(
            strip(&append("Nice.\n\nSecond para")),
            "Nice.\n\nSecond para"
        );
        assert_eq!(strip("plain  "), "plain");
        assert_eq!(strip(&footer()), "");
    }

    #[test]
    fn has_detects_note() {
        assert!(has(&append("x")));
        assert!(has("see Posted with prr"));
        assert!(!has("nothing here"));
    }
}
