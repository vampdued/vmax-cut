fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=assets/brand/vmax-cut.ico");
    println!("cargo:rerun-if-env-changed=MPV_LIB_DIR");

    if let Ok(dir) = std::env::var("MPV_LIB_DIR")
        && !dir.trim().is_empty()
    {
        println!("cargo:rustc-link-search=native={dir}");
    }
    println!("cargo:rustc-link-search=native=D:/libs/mpv");
    println!("cargo:rustc-link-search=native=bin");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/brand/vmax-cut.ico");
        res.compile()
            .expect("Failed to compile Windows icon resource (vmax-cut.ico)");
    }
}
