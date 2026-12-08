//! Noise and test-file path rules (M2 spec 5.4). Pure functions; the lists are
//! constants in M2 (editable in Settings later).

use crate::review::{FileStatus, NoiseKind};

const LOCKFILES: [&str; 18] = [
    "Cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lockb",
    "bun.lock",
    "Gemfile.lock",
    "poetry.lock",
    "Pipfile.lock",
    "uv.lock",
    "composer.lock",
    "go.sum",
    "flake.lock",
    "mix.lock",
    "Podfile.lock",
    "pubspec.lock",
    "packages.lock.json",
];

const VENDORED_SEGMENTS: [&str; 5] = [
    "vendor",
    "vendors",
    "third_party",
    "third-party",
    "node_modules",
];

const GENERATED_SEGMENTS: [&str; 2] = ["__generated__", "generated"];

const GENERATED_SUFFIXES: [&str; 8] = [
    ".min.js", ".min.css", ".map", ".pb.go", "_pb2.py", ".pb.h", ".pb.cc", ".g.dart",
];

const TEST_SEGMENTS: [&str; 5] = ["test", "tests", "__tests__", "spec", "e2e"];

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Directory segments (everything before the basename).
fn dir_segments(path: &str) -> impl Iterator<Item = &str> {
    let mut it = path.split('/').collect::<Vec<_>>();
    it.pop();
    it.into_iter()
}

pub fn is_lockfile(path: &str) -> bool {
    LOCKFILES.contains(&basename(path))
}

pub fn is_vendored(path: &str) -> bool {
    dir_segments(path).any(|s| VENDORED_SEGMENTS.contains(&s))
}

pub fn is_generated(path: &str) -> bool {
    let base = basename(path);
    if GENERATED_SUFFIXES.iter().any(|s| base.ends_with(s)) {
        return true;
    }
    // `*.designer.cs`
    if base.ends_with(".designer.cs") {
        return true;
    }
    // `*.generated.*`: a `.generated.` between a stem and an extension.
    if let Some(i) = base.find(".generated.")
        && i > 0
        && base.len() > i + ".generated.".len()
    {
        return true;
    }
    dir_segments(path).any(|s| GENERATED_SEGMENTS.contains(&s))
}

/// Why a file counts as noise, if it does. Lockfile wins over vendored over
/// generated over rename.
pub fn noise_kind(
    path: &str,
    status: FileStatus,
    additions: u32,
    deletions: u32,
) -> Option<NoiseKind> {
    if is_lockfile(path) {
        Some(NoiseKind::Lockfile)
    } else if is_vendored(path) {
        Some(NoiseKind::Vendored)
    } else if is_generated(path) {
        Some(NoiseKind::Generated)
    } else if status == FileStatus::Renamed && additions + deletions == 0 {
        Some(NoiseKind::Rename)
    } else {
        None
    }
}

pub fn is_test_path(path: &str) -> bool {
    if dir_segments(path).any(|s| TEST_SEGMENTS.contains(&s)) {
        return true;
    }
    let base = basename(path);
    let Some((stem, ext)) = base.rsplit_once('.') else {
        return false;
    };
    stem.ends_with("_test")
        || stem.ends_with(".test")
        || stem.ends_with(".spec")
        || (stem.starts_with("test_") && ext == "py")
        || (stem.ends_with("Test") && ext == "java")
        || (stem.ends_with("Tests") && ext == "cs")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(path: &str) -> Option<NoiseKind> {
        noise_kind(path, FileStatus::Modified, 3, 1)
    }

    #[test]
    fn lockfiles_by_basename() {
        for p in [
            "Cargo.lock",
            "web/pnpm-lock.yaml",
            "a/b/go.sum",
            "x/packages.lock.json",
            "bun.lockb",
        ] {
            assert_eq!(n(p), Some(NoiseKind::Lockfile), "{p}");
        }
        assert_eq!(n("docs/Cargo.lock.md"), None);
        assert_eq!(n("src/lock.rs"), None);
    }

    #[test]
    fn vendored_segments() {
        for p in [
            "vendor/x.go",
            "a/third_party/b.c",
            "a/node_modules/b/index.js",
            "third-party/x",
            "vendors/y",
        ] {
            assert_eq!(n(p), Some(NoiseKind::Vendored), "{p}");
        }
        // The basename is not a segment.
        assert_eq!(n("src/vendor"), None);
        assert_eq!(n("src/vendored/a.rs"), None);
    }

    #[test]
    fn generated_paths() {
        for p in [
            "dist/app.min.js",
            "a.min.css",
            "bundle.js.map",
            "api/x.pb.go",
            "x_pb2.py",
            "x.pb.h",
            "x.pb.cc",
            "src/types.generated.ts",
            "lib/a.g.dart",
            "Form1.designer.cs",
            "src/__generated__/a.ts",
            "web/src/generated/Foo.ts",
            "generated/x.rs",
        ] {
            assert_eq!(n(p), Some(NoiseKind::Generated), "{p}");
        }
        assert_eq!(n("src/generated.rs"), None);
        assert_eq!(n("src/regenerated/x.rs"), None);
    }

    #[test]
    fn rename_only_without_changes() {
        assert_eq!(
            noise_kind("b.rs", FileStatus::Renamed, 0, 0),
            Some(NoiseKind::Rename)
        );
        assert_eq!(noise_kind("b.rs", FileStatus::Renamed, 2, 0), None);
        assert_eq!(noise_kind("b.rs", FileStatus::Modified, 0, 0), None);
    }

    #[test]
    fn lockfile_beats_rename() {
        assert_eq!(
            noise_kind("Cargo.lock", FileStatus::Renamed, 0, 0),
            Some(NoiseKind::Lockfile)
        );
    }

    #[test]
    fn test_paths() {
        for p in [
            "test/a.rs",
            "crates/x/tests/api.rs",
            "web/src/__tests__/a.ts",
            "spec/models/user_spec.rb",
            "web/e2e/inbox.spec.ts",
            "pkg/a_test.go",
            "web/src/a.test.tsx",
            "web/src/a.spec.ts",
            "tests_py/test_foo.py",
            "src/FooTest.java",
            "src/FooTests.cs",
        ] {
            assert!(is_test_path(p), "{p}");
        }
        for p in [
            "src/main.rs",
            "src/testing.rs",
            "src/contest/a.rs",
            "test_foo.rs",
            "docs/spec.md",
            "src/attest.go",
        ] {
            assert!(!is_test_path(p), "{p}");
        }
    }
}
