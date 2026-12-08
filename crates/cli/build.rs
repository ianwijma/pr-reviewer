// rust-embed only tracks files that existed at the last compile. Rebuild this
// crate whenever anything under ui-dist changes (cargo scans it recursively).
fn main() {
    println!("cargo:rerun-if-changed=ui-dist");
    println!("cargo:rerun-if-changed=build.rs");
}
