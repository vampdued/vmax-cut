fn main() {
    println!("cargo:rerun-if-env-changed=MPV_LIB_DIR");

    if let Ok(dir) = std::env::var("MPV_LIB_DIR")
        && !dir.trim().is_empty()
    {
        println!("cargo:rustc-link-search=native={dir}");
    }
    println!("cargo:rustc-link-search=native=D:/libs/mpv");
    println!("cargo:rustc-link-search=native=bin");
}
