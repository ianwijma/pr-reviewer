//! `prr theme check <file>...`: the static part of `docs/designs/themes/tools/check-theme.mjs`
//! (decisions 51, 57): contrast (WCAG AA, 4.5:1) of every token pair a theme sets, states, hook
//! coverage and the hard rules of THEMING.md (no layout properties, no remote CSS). Layout compare
//! and clipping need a browser and stay repo tools.
//!
//! Contrast is computed from the resolved tokens (`:root` rules, light and dark), not from rendered
//! pixels, so a rule that paints a different colour on a hook is not seen here.

mod color;
mod css;

use color::{Eval, Rgba, WHITE, over, ratio};
use css::{Rule, Sheet};
use std::collections::HashMap;
use std::path::PathBuf;

/// Hook patterns the app renders, generated from `web/src` by `build.rs` (`*` = a run-time part).
const KNOWN_HOOKS: &str = include_str!(concat!(env!("OUT_DIR"), "/known_hooks.txt"));

const AA: f64 = 4.5;

/// Tokens every theme must set (THEMING.md: "required"). The rest has fallbacks.
const REQUIRED: &[&str] = &[
    "bg",
    "surface",
    "surface-2",
    "surface-3",
    "raised",
    "card",
    "field",
    "text",
    "text-2",
    "text-3",
    "accent",
    "accent-fill",
    "on-accent",
    "accent-bg",
    "sel-bg",
    "focus",
    "ok",
    "warn",
    "bad",
    "ai",
    "ok-bg",
    "warn-bg",
    "bad-bg",
    "ai-bg",
    "border",
    "border-strong",
    "diff-add",
    "diff-del",
    "gutter",
];

/// Properties a theme must never set (THEMING.md hard rule 2).
const LAYOUT_PROPS: &[&str] = &[
    "display",
    "position",
    "margin",
    "padding",
    "width",
    "height",
    "min-width",
    "max-width",
    "min-height",
    "max-height",
    "gap",
    "row-gap",
    "column-gap",
    "overflow",
    "overflow-x",
    "overflow-y",
    "border-width",
    "font-size",
    "line-height",
    "text-transform",
    "transform",
    "float",
    "inset",
    "top",
    "left",
    "right",
    "bottom",
    "flex",
    "order",
    "z-index",
];

const SLOT_TOKENS: &[&str] = &["--topbar-lights-w", "--app-inset", "--pane-gap"];

#[derive(Default, Debug)]
pub struct Report {
    pub failures: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Under {
    /// Painted straight on the page (`--bg`).
    Page,
    /// Painted on `--surface`.
    Surface,
}

/// Check one theme file. Returns whether it passes (no failures).
pub fn run(files: &[PathBuf]) -> anyhow::Result<bool> {
    let mut all_ok = true;
    for f in files {
        let src = std::fs::read_to_string(f)
            .map_err(|e| anyhow::anyhow!("cannot read {}: {e}", f.display()))?;
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let r = check_source(&src, &known_hooks());
        for m in &r.failures {
            println!("FAIL  {name}: {m}");
        }
        for m in &r.warnings {
            println!("WARN  {name}: {m}");
        }
        println!(
            "RESULT {name}: {} ({} failures, {} warnings)",
            if r.failures.is_empty() {
                "PASS"
            } else {
                "FAIL"
            },
            r.failures.len(),
            r.warnings.len()
        );
        all_ok &= r.failures.is_empty();
    }
    Ok(all_ok)
}

pub fn known_hooks() -> Vec<&'static str> {
    KNOWN_HOOKS.lines().filter(|l| !l.is_empty()).collect()
}

pub fn check_source(src: &str, hooks: &[&str]) -> Report {
    let sheet = css::parse(src);
    let mut rep = Report::default();
    let light = tokens(&sheet, false);
    let dark = tokens(&sheet, true);
    for (scheme, vars, is_dark) in [("light", &light, false), ("dark", &dark, true)] {
        let ev = Eval {
            vars,
            dark: is_dark,
        };
        check_tokens(scheme, &ev, vars, &mut rep);
    }
    check_rules(&sheet, &mut rep);
    check_hooks(&sheet, hooks, &mut rep);
    rep
}

// ---------------------------------------------------------------- tokens

/// The custom properties a scheme sees: plain `:root`, then `:root[data-theme=X]` and
/// `prefers-color-scheme` blocks, each in source order. Other media blocks are accessibility variants.
fn tokens(sheet: &Sheet, dark: bool) -> HashMap<String, String> {
    let want = if dark { "dark" } else { "light" };
    let mut staged: Vec<(u8, usize, &Rule)> = Vec::new();
    for (i, r) in sheet.rules.iter().enumerate() {
        let media_scheme = match r.media.as_deref() {
            None => None,
            Some(m) if m.contains("prefers-color-scheme: dark") => Some("dark"),
            Some(m) if m.contains("prefers-color-scheme: light") => Some("light"),
            Some(_) => continue,
        };
        if media_scheme.is_some_and(|m| m != want) {
            continue;
        }
        for sel in css::split_top(&r.selector, ',') {
            let s: String = sel.split_whitespace().collect();
            let level = if s == ":root" || s == "html" {
                Some(0)
            } else if s == format!(":root[data-theme=\"{want}\"]")
                || s == format!(":root[data-theme='{want}']")
            {
                Some(1)
            } else if media_scheme.is_some() && s.starts_with(":root:not([data-theme=") {
                // `:root:not([data-theme="light"])` in a dark media block: dark when no theme is forced
                (!s.contains(want)).then_some(1)
            } else {
                None
            };
            if let Some(l) = level {
                staged.push((l, i, r));
            }
        }
    }
    staged.sort_by_key(|(l, i, _)| (*l, *i));
    let mut vars = HashMap::new();
    for (_, _, r) in staged {
        for (k, v) in &r.decls {
            if k.starts_with("--") {
                vars.insert(k.clone(), v.clone());
            }
        }
    }
    vars
}

fn first<'a>(ev: &Eval, chain: &[&'a str]) -> Option<(&'a str, Vec<Rgba>)> {
    chain.iter().find_map(|n| ev.token(n).map(|c| (*n, c)))
}

fn check_tokens(scheme: &str, ev: &Eval, vars: &HashMap<String, String>, rep: &mut Report) {
    // required tokens and unreadable values
    for t in REQUIRED {
        match vars.get(&format!("--{t}")) {
            None => rep
                .failures
                .push(format!("[{scheme}] missing required token --{t}")),
            Some(v) if ev.token(t).is_none() => {
                rep.warnings
                    .push(format!("[{scheme}] cannot read the colour of --{t}: {v}"));
            }
            _ => {}
        }
    }
    // states: hover, focus, selected, disabled
    let page = first(ev, &["bg"]).map_or(WHITE, |(_, c)| over(c[0], WHITE));
    let surface = first(ev, &["surface"]).map_or(page, |(_, c)| over(c[0], page));
    if !vars.contains_key("--row-hover") {
        rep.warnings.push(format!(
            "[{scheme}] state hover: --row-hover is not set (falls back to --surface-2)"
        ));
    }
    if let Some((_, f)) = first(ev, &["focus"]) {
        let worst = f
            .iter()
            .map(|c| ratio(&over(*c, surface), &surface))
            .fold(f64::MAX, f64::min);
        if worst < 3.0 {
            rep.warnings.push(format!(
                "[{scheme}] state focus: --focus is only {worst:.2}:1 against --surface (3:1 advised for a focus ring)"
            ));
        }
    }
    for (state, chain) in [
        ("selected", &["sel-bg"][..]),
        ("hover", &["row-hover", "surface-2"][..]),
    ] {
        if let Some((n, c)) = first(ev, chain) {
            let worst = c
                .iter()
                .map(|x| ratio(&over(*x, surface), &surface))
                .fold(f64::MAX, f64::min);
            let ring = vars
                .get("--sel-ring")
                .is_some_and(|v| !v.trim().eq_ignore_ascii_case("transparent"));
            if worst < 1.04 && !(state == "selected" && ring) {
                rep.warnings.push(format!(
                    "[{scheme}] state {state}: --{n} is hard to tell from --surface ({worst:.2}:1) and there is no ring"
                ));
            }
        }
    }
    let mut pairs: Vec<Pair> = Vec::new();
    let mut add = |fg: &[&'static str], bgc: &[&'static str], under: Under, hard: bool| {
        pairs.push(Pair {
            fg: fg.to_vec(),
            bg: bgc.to_vec(),
            under,
            hard,
        });
    };
    let text = ["text", "text-2", "text-3"];
    // text on neutral surfaces
    for t in text {
        for (b, u) in [
            ("bg", Under::Page),
            ("surface", Under::Surface),
            ("surface-2", Under::Surface),
            ("raised", Under::Surface),
            ("card", Under::Surface),
            ("field", Under::Surface),
        ] {
            // text straight on the page colour: windows and panels paint their own surface over it
            add(&[t], &[b], u, b != "bg");
        }
        add(&[t], &["glass-fill"], Under::Page, true);
        add(&[t], &["sidebar-fill", "glass-fill"], Under::Page, true);
        add(&[t], &["dialog-bar", "surface-2"], Under::Surface, true);
        add(&[t], &["surface-3"], Under::Surface, t != "text-3");
        // selected, current, hover rows
        // Selected and current rows set their own text colour (--on-sel, hook rules), so only the
        // hover fill and the accent tint are hard for the three text tokens.
        let sel_fg: &[&'static str] = if t == "text" {
            &["on-sel", "text"]
        } else {
            &[t]
        };
        add(sel_fg, &["sel-bg"], Under::Surface, t == "text");
        for b in ["row-current", "row-selected"] {
            add(&[t], &[b], Under::Surface, false);
        }
        add(&[t], &["row-hover"], Under::Surface, t != "text-3");
        add(&[t], &["accent-bg"], Under::Surface, t != "text-3");
        // diff lines and gutter
        for b in [
            "diff-add",
            "diff-del",
            "diff-hunk",
            "diff-sel",
            "gutter",
            "gutter-add",
            "gutter-del",
        ] {
            add(&[t], &[b], Under::Surface, t != "text-3");
        }
    }
    for b in ["gutter", "gutter-add", "gutter-del"] {
        add(&["gutter-text", "text-3"], &[b], Under::Surface, true);
    }
    for b in ["gutter-add", "gutter-del"] {
        add(
            &["gutter-text-on-tint", "gutter-text", "text-3"],
            &[b],
            Under::Surface,
            true,
        );
    }
    for s in ["syn-kw", "syn-str", "syn-fn", "syn-cm"] {
        for b in ["surface", "diff-add", "diff-del", "diff-sel"] {
            add(&[s], &[b], Under::Surface, true);
        }
    }
    // status text and tinted fills
    for (s, tint) in [
        ("ok", "ok-bg"),
        ("warn", "warn-bg"),
        ("bad", "bad-bg"),
        ("ai", "ai-bg"),
    ] {
        for b in ["surface", "raised", "card"] {
            add(&[s], &[b], Under::Surface, true);
        }
        add(&[s], &[tint], Under::Surface, true);
        add(&["text"], &[tint], Under::Surface, true);
    }
    // accent
    add(&["link", "accent"], &["surface"], Under::Surface, true);
    add(&["accent"], &["raised"], Under::Surface, true);
    add(
        &["on-accent-bg", "text"],
        &["accent-bg"],
        Under::Surface,
        true,
    );
    add(&["on-accent"], &["accent-fill"], Under::Surface, true);
    add(
        &["on-accent"],
        &["tint-fill", "accent-fill"],
        Under::Surface,
        true,
    );
    // glyphs (brand mark, checkbox tick, step marker): not text, so advice only
    add(
        &["mark-fg"],
        &["tint-fill", "accent-fill"],
        Under::Surface,
        false,
    );
    add(&["accent-fg"], &["accent"], Under::Surface, false);
    add(
        &["check-fg", "accent-fg"],
        &["check-bg", "accent"],
        Under::Surface,
        false,
    );
    add(
        &["bubble-me-fg", "on-accent"],
        &["bubble-me-bg", "tint-fill", "accent-fill"],
        Under::Surface,
        true,
    );
    add(&["text"], &["bubble-ai-bg", "raised"], Under::Surface, true);
    // the selected segment text is a pair with the fill; a theme that sets only the fill must colour the text in a rule
    add(&["seg-on-fg"], &["seg-on"], Under::Surface, true);
    if vars.contains_key("--seg-on") && !vars.contains_key("--seg-on-fg") {
        rep.warnings.push(format!(
            "[{scheme}] --seg-on is set without --seg-on-fg (the two are a pair)"
        ));
    }
    add(&["on-sel", "text"], &["sel-bg"], Under::Surface, true);
    add(&["ai-btn-fg"], &["ai-btn-bg"], Under::Surface, true);
    add(
        &["disabled-fg", "text-3"],
        &["disabled-bg", "surface-3"],
        Under::Surface,
        true,
    );
    add(
        &["on-ok-solid", "on-ok", "surface"],
        &["ok-solid", "ok"],
        Under::Surface,
        true,
    );
    add(&["forge-gh-fg"], &["forge-gh-bg"], Under::Surface, true);
    add(&["forge-bb-fg"], &["forge-bb-bg"], Under::Surface, true);
    for b in ["ctl-top", "ctl-bot", "ctl-base"] {
        add(&["text"], &[b], Under::Surface, true);
    }
    for p in pairs {
        let (Some((fname, fg)), Some((bname, bgc))) = (first(ev, &p.fg), first(ev, &p.bg)) else {
            continue;
        };
        let under = if p.under == Under::Page {
            page
        } else {
            surface
        };
        let mut worst = (f64::MAX, WHITE, WHITE);
        let mut sum = 0.0;
        for b in &bgc {
            let b = over(*b, under);
            let mut at_stop = f64::MAX;
            for f in &fg {
                let f = over(*f, b);
                let r = ratio(&f, &b);
                at_stop = at_stop.min(r);
                if r < worst.0 {
                    worst = (r, f, b);
                }
            }
            sum += at_stop;
        }
        // A gradient fill (several stops) fails when its average fails: text sits in the middle of it,
        // so one stop at the very edge only warns.
        let mean = sum / bgc.len() as f64;
        if worst.0 < AA {
            let msg = format!(
                "[{scheme}] contrast --{fname} on --{bname}: {:.2}:1, needs {AA}:1 ({} on {})",
                worst.0,
                worst.1.hex(),
                worst.2.hex()
            );
            if p.hard && (bgc.len() == 1 || mean < AA) {
                rep.failures.push(msg);
            } else {
                rep.warnings.push(msg);
            }
        }
    }
}

struct Pair {
    fg: Vec<&'static str>,
    bg: Vec<&'static str>,
    under: Under,
    hard: bool,
}

// ---------------------------------------------------------------- rules

fn check_rules(sheet: &Sheet, rep: &mut Report) {
    for a in &sheet.at_rules {
        if a.starts_with("@import") {
            rep.failures
                .push(format!("{a}: themes must not import CSS (no remote CSS)"));
        } else if a.starts_with("@font-face") {
            rep.warnings.push(
                "@font-face: bundled fonts are not allowed in a theme (name a font stack instead)"
                    .into(),
            );
        }
    }
    let mut seen = std::collections::HashSet::new();
    let note = |set: &mut std::collections::HashSet<String>, v: &mut Vec<String>, m: String| {
        if set.insert(m.clone()) {
            v.push(m);
        }
    };
    for r in &sheet.rules {
        let sel = r.selector.split_whitespace().collect::<Vec<_>>().join(" ");
        let pseudo_el = sel.contains("::");
        let rootish = sel
            .split(',')
            .all(|s| s.trim().starts_with(":root") || s.trim() == "html");
        for (k, v) in &r.decls {
            let lower = v.to_ascii_lowercase();
            if remote_url(&lower) {
                note(
                    &mut seen,
                    &mut rep.failures,
                    format!("remote url in `{k}` of {sel} (no remote CSS)"),
                );
            }
            if SLOT_TOKENS.contains(&k.as_str()) && !is_length(v) {
                note(
                    &mut seen,
                    &mut rep.failures,
                    format!("layout token {k} must be a length (0px, 12px, ...), got `{v}`"),
                );
            }
            if k.starts_with("--") {
                continue;
            }
            if !pseudo_el && !rootish && LAYOUT_PROPS.contains(&k.as_str()) {
                note(
                    &mut seen,
                    &mut rep.failures,
                    format!("layout property `{k}` in {sel} (themes never change layout)"),
                );
            }
            if k == "font-weight" && !weight_ok(v) {
                note(
                    &mut seen,
                    &mut rep.warnings,
                    format!(
                        "font-weight `{v}` in {sel}: only the default weights are safe (prefer colour for emphasis)"
                    ),
                );
            }
        }
        if has_class_or_id(&sel) {
            note(
                &mut seen,
                &mut rep.warnings,
                format!(
                    "selector `{sel}` targets a class or id; use [data-prr], [data-ui] and state attributes"
                ),
            );
        }
    }
}

/// A `url(...)` that points at the network (a `data:` URI may mention http inside its XML).
fn remote_url(v: &str) -> bool {
    v.match_indices("url(").any(|(i, _)| {
        let arg = v[i + 4..].trim_start().trim_start_matches(['"', '\'']);
        arg.starts_with("http:") || arg.starts_with("https:") || arg.starts_with("//")
    })
}

fn is_length(v: &str) -> bool {
    let v = v.trim();
    if v.starts_with("var(") || v.starts_with("calc(") {
        return true;
    }
    let num = v.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    let unit = &v[num.len()..];
    num.parse::<f64>().is_ok()
        && (unit.is_empty() && num == "0" || matches!(unit, "px" | "rem" | "em" | "%"))
}

fn weight_ok(v: &str) -> bool {
    let v = v.trim();
    v.starts_with("var(")
        || matches!(
            v,
            "400" | "500" | "600" | "650" | "700" | "normal" | "bold" | "inherit" | "initial"
        )
}

/// A `.class` or `#id` outside brackets, quotes and parentheses.
fn has_class_or_id(sel: &str) -> bool {
    let (mut sq, mut par) = (0i32, 0i32);
    let mut quote: Option<char> = None;
    let cs: Vec<char> = sel.chars().collect();
    for (i, &c) in cs.iter().enumerate() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '[' => sq += 1,
            ']' => sq -= 1,
            '(' => par += 1,
            ')' => par -= 1,
            '.' | '#'
                if sq == 0
                    && par == 0
                    && cs
                        .get(i + 1)
                        .is_some_and(|n| n.is_ascii_alphabetic() || *n == '_' || *n == '-') =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

// ---------------------------------------------------------------- hooks

fn check_hooks(sheet: &Sheet, hooks: &[&str], rep: &mut Report) {
    if hooks.is_empty() {
        rep.warnings.push("hook coverage skipped: this build has no hook list (web/src was not found at build time)".into());
        return;
    }
    let mut seen = std::collections::HashSet::new();
    for r in &sheet.rules {
        for (op, val) in data_prr_selectors(&r.selector) {
            if !hook_known(&op, &val, hooks) && seen.insert(format!("{op}{val}")) {
                // a hook the app does not render is harmless (the rule never matches), so advice only
                rep.warnings.push(format!(
                    "unknown hook [data-prr{op}=\"{val}\"] in {}",
                    short(&r.selector)
                ));
            }
        }
    }
}

fn short(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 70 {
        format!("{}...", s.chars().take(70).collect::<String>())
    } else {
        s
    }
}

/// `[data-prr="x"]`, `[data-prr^="x"]`, ... in a selector: (operator, value).
fn data_prr_selectors(sel: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = sel;
    while let Some(p) = rest.find("[data-prr") {
        let after = &rest[p + "[data-prr".len()..];
        let Some(end) = after.find(']') else { break };
        let inner = &after[..end];
        rest = &after[end..];
        let Some(eq) = inner.find('=') else { continue };
        let op = inner[..eq].trim().to_string();
        if !matches!(op.as_str(), "" | "^" | "$" | "*" | "~" | "|") {
            continue;
        }
        let val = inner[eq + 1..]
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .to_string();
        out.push((op, val));
    }
    out
}

/// An exact hook. A pattern like `*.row` (the base comes from the caller at run time) matches only
/// when what is left in front of `.row` is itself a known hook or a known top-level name.
fn exact_known(val: &str, hooks: &[&str], depth: u8) -> bool {
    hooks.iter().any(|p| match p.strip_prefix('*') {
        Some(tail) if !tail.contains('*') && val.len() > tail.len() && val.ends_with(tail) => {
            let base = &val[..val.len() - tail.len()];
            depth < 6
                && (exact_known(base, hooks, depth + 1)
                    || hooks
                        .iter()
                        .any(|h| !h.starts_with('*') && h.split('.').next() == Some(base)))
        }
        Some(_) => glob(p, val),
        None => glob(p, val),
    })
}

pub fn hook_known(op: &str, val: &str, hooks: &[&str]) -> bool {
    if matches!(op, "" | "~") {
        return exact_known(val, hooks, 0);
    }
    hooks.iter().any(|p| match op {
        "^" | "|" => match p.find('*') {
            None => p.starts_with(val),
            Some(0) => false,
            Some(i) => p[..i].starts_with(val) || val.starts_with(&p[..i]),
        },
        "$" => match p.rfind('*') {
            None => p.ends_with(val),
            Some(i) if i + 1 == p.len() => false,
            Some(i) => p[i + 1..].ends_with(val) || val.ends_with(&p[i + 1..]),
        },
        _ => p.split('*').any(|c| !c.is_empty() && c.contains(val)),
    })
}

/// `*` matches any text (including none).
fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let (head, tail) = (parts[0], parts[parts.len() - 1]);
    if !text.starts_with(head) || text.len() < head.len() + tail.len() || !text.ends_with(tail) {
        return false;
    }
    let mut pos = head.len();
    let limit = text.len() - tail.len();
    for mid in &parts[1..parts.len() - 1] {
        match text[pos..limit].find(mid) {
            Some(i) => pos += i + mid.len(),
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_and_hook_ops() {
        let hooks = [
            "inbox.list.row",
            "*.header",
            "settings.*.help",
            "review.files",
        ];
        assert!(hook_known("", "inbox.list.row", &hooks));
        assert!(hook_known("", "review.files.header", &hooks));
        assert!(!hook_known("", "review.fiels.header", &hooks));
        assert!(hook_known("", "settings.diff.help", &hooks));
        assert!(!hook_known("", "inbox.lisst.row", &hooks));
        assert!(hook_known("^", "inbox.list", &hooks));
        assert!(hook_known("$", "list.row", &hooks));
        assert!(!hook_known("^", "inbx", &hooks));
    }

    #[test]
    fn selectors_are_extracted() {
        let v =
            data_prr_selectors("[data-prr$=\"diff.line\"][data-kind=\"add\"], a [data-prr='x.y']");
        assert_eq!(
            v,
            vec![
                ("$".to_string(), "diff.line".to_string()),
                (String::new(), "x.y".to_string())
            ]
        );
    }

    #[test]
    fn length_tokens() {
        assert!(is_length("0px") && is_length("12px") && is_length("0") && is_length("var(--x)"));
        assert!(!is_length("red") && !is_length("12"));
    }
}
