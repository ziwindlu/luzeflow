fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let source = "../../native/network/Client.m";
        println!("cargo:rerun-if-changed={source}");
        println!("cargo:rerun-if-changed=../../native/network/Client.h");
        cc::Build::new()
            .file(source)
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("luzeflow_network_client");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
