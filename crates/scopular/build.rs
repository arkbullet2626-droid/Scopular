fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint UI failed to compile");

    // Windows: embed the app icon (resource #1, also used by the tray) and the
    // manifest (per-monitor DPI awareness, modern menus).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=windows/scopular.rc");
        println!("cargo:rerun-if-changed=windows/scopular.manifest");
        println!("cargo:rerun-if-changed=../../assets/scopular.ico");
        embed_resource::compile("windows/scopular.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("embedding Windows resources failed");
    }
}
