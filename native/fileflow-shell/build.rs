fn main() {
    let path = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("exports.def");
    println!("cargo:rustc-link-arg-cdylib=/DEF:{}", path.display());
    println!("cargo:rerun-if-changed=exports.def");
}
