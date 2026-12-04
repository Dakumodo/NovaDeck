//! Incrusta en el ejecutable el icono y los datos de versión (`novadeck.rc`).
//! La versión sale del `Cargo.toml`.

fn main() {
    println!("cargo:rerun-if-changed=novadeck.rc");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    let v = |k: &str| std::env::var(k).unwrap_or_else(|_| "0".into());
    let defines = [
        format!("VERSION_MAJOR={}", v("CARGO_PKG_VERSION_MAJOR")),
        format!("VERSION_MINOR={}", v("CARGO_PKG_VERSION_MINOR")),
        format!("VERSION_PATCH={}", v("CARGO_PKG_VERSION_PATCH")),
        format!("VERSION_STR=\"{}\"", v("CARGO_PKG_VERSION")),
    ];
    embed_resource::compile("novadeck.rc", &defines)
        .manifest_optional()
        .unwrap();
}
