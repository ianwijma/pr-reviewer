//! `cargo run -- <out-file>` writes the generated TypeScript.
fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "generated/bindings.ts".into());
    spike_typegen_specta::export_to(&out);
    println!("wrote {out}");
}
