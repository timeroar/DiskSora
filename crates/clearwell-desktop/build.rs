fn main() {
    println!("cargo:rerun-if-changed=winres");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // GPUI already links manifest resource #1. The Windows distribution
        // applies the application's execution level to the staged EXE.
        embed_resource::compile("winres/dupclean.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Windows resources");
    }
}
