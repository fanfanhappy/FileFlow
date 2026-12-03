fn main() {
    println!(
        "cargo:rustc-env=FILEFLOW_BUILD_TIMESTAMP={}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    );
    tauri_build::build()
}
