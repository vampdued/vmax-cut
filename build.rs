fn main() {
    println!("cargo:rerun-if-env-changed=MPV_LIB_DIR");
    println!("cargo:rerun-if-env-changed=FFMPEG_LIBS_DIR");
    println!("cargo:rerun-if-env-changed=FFMPEG_INCLUDE_DIR");
    println!("cargo:rerun-if-env-changed=FFMPEG_DLL_PATH");

    if let Ok(dir) = std::env::var("MPV_LIB_DIR")
        && !dir.trim().is_empty()
    {
        println!("cargo:rustc-link-search=native={dir}");
    }
    if let Ok(dir) = std::env::var("FFMPEG_LIBS_DIR")
        && !dir.trim().is_empty()
    {
        println!("cargo:rustc-link-search=native={dir}");
    }
    println!("cargo:rustc-link-search=native=D:/libs/mpv");
    println!("cargo:rustc-link-search=native=D:/libs/ffmpeg/lib");
    println!("cargo:rustc-link-search=native=bin");
}
