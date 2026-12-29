fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/photos_picker.m");
        cc::Build::new()
            .file("src/photos_picker.m")
            .flag("-fobjc-arc")
            .compile("picos_photos_picker");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
