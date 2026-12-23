fn main() {
    println!("cargo:rerun-if-changed=winres");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // GPUI already links manifest resource #1. The Windows distribution
        // applies the application's execution level to the staged EXE.
        let version = [
            concat!("APP_VERSION_FULL=", env!("CARGO_PKG_VERSION")),
            concat!("APP_MAJOR=", env!("CARGO_PKG_VERSION_MAJOR")),
            concat!("APP_MINOR=", env!("CARGO_PKG_VERSION_MINOR")),
            concat!("APP_PATCH=", env!("CARGO_PKG_VERSION_PATCH")),
        ];
        embed_resource::compile("winres/disksora.rc", version)
            .manifest_required()
            .expect("Windows resources");
    }
}
