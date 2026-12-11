//! Gives the executable its manifest, its icon and its version details.

fn main() {
    // The manifest: the MSVC linker embeds it directly.
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("loftbar.manifest");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    // The manifest carries its own requestedExecutionLevel.
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");

    // The icon and the version details: compiled from loftbar.rc with the version of
    // the package, so the number is written in one place only.
    println!("cargo:rerun-if-changed=loftbar.rc");
    println!("cargo:rerun-if-changed=assets/loftbar.ico");
    let version = env!("CARGO_PKG_VERSION");
    let mut numbers = version.split('.');
    let mut part = |name: &str| format!("VERSION_{name}={}", numbers.next().unwrap_or("0"));
    let macros = [part("MAJOR"), part("MINOR"), part("PATCH"), format!("VERSION_STRING=\"{version}\"")];
    if let Err(error) = embed_resource::compile("loftbar.rc", &macros).manifest_optional() {
        panic!("the resources could not be compiled: {error}");
    }
}
