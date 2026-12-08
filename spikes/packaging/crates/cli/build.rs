// rust-embed only tracks files that existed at the last compile. Tell cargo to
// rebuild this crate whenever anything under web/dist changes (cargo scans the
// directory recursively). With the folder missing, cargo reruns this script each time.
fn main() {
    println!("cargo:rerun-if-changed=ui-dist");
    println!("cargo:rerun-if-changed=build.rs");
}
