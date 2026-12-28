//! These directories are embedded, and cargo does not notice new files in them by itself.

fn main() {
    println!("cargo:rerun-if-changed=migrations");
    println!("cargo:rerun-if-changed=skills");
    println!("cargo:rerun-if-changed=../../web/dist");
}
