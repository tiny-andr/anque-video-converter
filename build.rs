fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=vendor/ffmpeg/ffmpeg.exe");
    println!("cargo:rustc-check-cfg=cfg(bundled_ffmpeg)");

    // Embedding ffmpeg is opt-in: `cargo build --release --features bundled`.
    // The binary is ~98 MB - far too heavy for ordinary debug builds.
    let manifest_dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ffmpeg = manifest_dir.join("vendor").join("ffmpeg").join("ffmpeg.exe");
    if std::env::var("CARGO_FEATURE_BUNDLED").is_ok() {
        if ffmpeg.is_file() {
            println!("cargo:rustc-cfg=bundled_ffmpeg");
        } else {
            panic!("feature `bundled` needs vendor/ffmpeg/ffmpeg.exe; run `python vendor/fetch_ffmpeg.py` first");
        }
    }

    #[cfg(target_os = "windows")]
    {
        // Same Cargo.toml version the title bar and updater compare against.
        let version = std::env::var("CARGO_PKG_VERSION").expect("Cargo provides CARGO_PKG_VERSION");
        let ico = manifest_dir.join("assets").join("app.ico");
        let mut res = winresource::WindowsResource::new();
        if ico.is_file() {
            res.set_icon(ico.to_str().unwrap());
        }
        res.set("CompanyName", "tiny-andr");
        res.set("FileDescription", "Anque Video Converter");
        res.set("FileVersion", &version);
        res.set("ProductName", "Anque Video Converter");
        res.set("ProductVersion", &version);
        res.set("InternalName", "anque_video_converter");
        res.set("OriginalFilename", "anque_video_converter.exe");
        res.set("LegalCopyright", "MIT License. Bundles FFmpeg (GPLv3) by FFmpeg developers.");
        res.compile().expect("embed Windows icon and version resources");
    }
}