//! Puts the icon, the version and the manifest into the program.

fn main() {
    println!("cargo:rerun-if-changed=res");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let numbers = version.split('-').next().unwrap_or_default().replace('.', ",");
    let macros = [format!("VERSION_TEXT=\"{version}\""), format!("VERSION_NUMBERS={numbers},0")];
    embed_resource::compile("res/app.rc", macros).manifest_required().expect("the resources can be compiled");
}
