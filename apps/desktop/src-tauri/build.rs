fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/macos_eventkit.m");
        println!("cargo:rerun-if-changed=Info.plist");
        cc::Build::new()
            .file("src/macos_eventkit.m")
            .flag("-fobjc-arc")
            .flag("-fmodules")
            .compile("kuro_fetch_eventkit");
        println!("cargo:rustc-link-lib=framework=EventKit");
        println!("cargo:rustc-link-lib=framework=Foundation");
        // Half-bounce macOS linker hygiene: dead-strip unused code, dylibs, and binary exports.
        println!("cargo:rustc-link-arg=-Wl,-dead_strip");
        println!("cargo:rustc-link-arg=-Wl,-dead_strip_dylibs");
        println!("cargo:rustc-link-arg-bin=kuro-fetch-desktop=-Wl,-no_exported_symbols");
        // Embed Info.plist in the binary section so unsigned `tauri dev` carries
        // fast-launch keys and NSCalendarsFullAccessUsageDescription without SIGABRT.
        if let Ok(dir) = std::env::var("CARGO_MANIFEST_DIR") {
            let plist = std::path::Path::new(&dir).join("Info.plist");
            println!(
                "cargo:rustc-link-arg=-Wl,-sectcreate,__TEXT,__info_plist,{}",
                plist.display()
            );
        }
    }
    tauri_build::build()
}
