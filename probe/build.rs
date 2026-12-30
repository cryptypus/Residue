fn main() {
    for word in ["/NODEFAULTLIB", "/ENTRY:probe_entry", "/OPT:REF,ICF", "/DYNAMICBASE", "/NXCOMPAT", "/IGNORE:4216"] {
        println!("cargo:rustc-link-arg-cdylib={word}");
    }
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86") {
        println!("cargo:rustc-link-arg-cdylib=/SAFESEH:NO");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
