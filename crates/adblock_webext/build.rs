fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(unix)]
    pkg_config::Config::new()
        .probe("webkit2gtk-web-extension-4.1")
        .expect("webkit2gtk-web-extension-4.1 development files are required");
}
