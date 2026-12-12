// rust-embed only tracks files that existed at the last compile. Rebuild this
// crate whenever anything under ui-dist changes (cargo scans it recursively).
//
// Also: `prr theme check` needs the list of `data-prr` hooks the app renders. It is
// generated here from the web sources, never hand-kept (decision 57, WP5):
// every string literal in web/src/**/*.ts(x) that is only made of hook characters
// (a-z 0-9 . - and `${...}` holes) and has a dot is a hook or a hook template.
// A hole becomes `*`. A literal that starts or ends with a dot is a fragment that
// is joined with something else at run time (`prr + ".header"`), so it gets a `*` there too.
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    // The target triple of this build: `prr update` downloads the asset made for it.
    println!(
        "cargo:rustc-env=PRR_TARGET={}",
        std::env::var("TARGET").expect("TARGET")
    );
    println!("cargo:rerun-if-changed=ui-dist");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../web/src");

    let src = PathBuf::from("../../web/src");
    let mut files = Vec::new();
    collect(&src, &mut files);
    files.sort();
    let mut out: Vec<String> = Vec::new();
    for f in files {
        if let Ok(text) = fs::read_to_string(&f) {
            scan(&text, &mut out);
        }
    }
    out.sort();
    out.dedup();
    let dest = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("known_hooks.txt");
    let body = out.join("\n");
    if fs::read_to_string(&dest).ok().as_deref() != Some(body.as_str()) {
        fs::write(&dest, body).expect("write known_hooks.txt");
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if name != "node_modules" && name != "e2e" {
                collect(&p, out);
            }
        } else if (name.ends_with(".ts") || name.ends_with(".tsx"))
            && !name.contains(".test.")
            && !name.contains(".spec.")
        {
            out.push(p);
        }
    }
}

/// Replace every balanced `${...}` with `*`, then take every quoted run made only of hook characters.
fn scan(text: &str, out: &mut Vec<String>) {
    let chars: Vec<char> = text.chars().collect();
    let mut flat: Vec<char> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && chars.get(i + 1) == Some(&'{') {
            let mut depth = 0;
            let mut j = i + 1;
            while j < chars.len() {
                match chars[j] {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            flat.push('*');
            i = j + 1;
        } else {
            flat.push(chars[i]);
            i += 1;
        }
    }
    let is_quote = |c: char| c == '"' || c == '\'' || c == '`';
    let is_hook =
        |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '*');
    let mut i = 0;
    while i < flat.len() {
        if !is_quote(flat[i]) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < flat.len() && is_hook(flat[j]) {
            j += 1;
        }
        if j < flat.len() && flat[j] == flat[i] && j > i + 1 {
            let run: String = flat[i + 1..j].iter().collect();
            if let Some(p) = pattern(&run) {
                out.push(p);
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
}

fn pattern(run: &str) -> Option<String> {
    if !run.contains('.') {
        return None;
    }
    let first = run.chars().next()?;
    if !(first.is_ascii_lowercase() || first == '*' || first == '.') {
        return None;
    }
    let mut p = run.to_string();
    if p.starts_with('.') {
        p.insert(0, '*');
    }
    if p.ends_with('.') {
        p.push('*');
    }
    // needs at least two literal letters, so `*.*` or `.` never match everything
    if p.chars().filter(|c| c.is_ascii_lowercase()).count() < 2 {
        return None;
    }
    Some(p)
}
