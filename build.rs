//! Packs the pages that are read in the app, which are a third of the size that way.

fn main() {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo says where"));
    for page in ["HELP.md", "CHANGELOG.md", "ROADMAP.md"] {
        println!("cargo:rerun-if-changed={page}");
        let whole = std::fs::read(page).unwrap_or_else(|e| panic!("{page}: {e}"));
        std::fs::write(out.join(page), miniz_oxide::deflate::compress_to_vec(&whole, 10)).expect("there's room");
    }
}
