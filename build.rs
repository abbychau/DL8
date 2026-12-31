fn main() {
    println!("cargo:rerun-if-changed=assets/dl8.rc");
    println!("cargo:rerun-if-changed=assets/dl8.manifest");
    println!("cargo:rerun-if-changed=assets/app.ico");
    // Re-run when sources change so BUILD_DATETIME reflects the build that produced the exe.
    println!("cargo:rerun-if-changed=src");
    // The Chrome extension files are embedded into dl8.exe via include_str!/include_bytes!.
    println!("cargo:rerun-if-changed=chrome-extension");
    println!("cargo:rerun-if-changed=build.rs");

    // Local build date/time with UTC offset, shown in the About dialog.
    // Example: "2026-12-31 13:45:00 (UTC+08:00)".
    let now = chrono::Local::now();
    println!(
        "cargo:rustc-env=BUILD_DATETIME={}",
        now.format("%Y-%m-%d %H:%M:%S (UTC%:z)")
    );

    embed_resource::compile("assets/dl8.rc", embed_resource::NONE)
        .manifest_required()
        .expect("failed to embed Windows resources");
}
