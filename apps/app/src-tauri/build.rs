fn main() {
    // Windows GNU (MinGW ld.exe) auto-exports all global symbols for cdylibs,
    // which exceeds the 65,535 PE/COFF export ordinal limit for Tauri crates.
    // Desktop binaries link the rlib; Android/iOS use their own linkers.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        println!("cargo:rustc-cdylib-link-arg=-Wl,--exclude-all-symbols");
    }

    tauri_build::build()
}
