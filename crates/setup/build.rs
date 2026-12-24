//! Puts the icon, the version and the bundle into the setup. The bundle is made by `tools/package.ps1`;
//! without one the setup can be built, but has nothing to install.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=../app/res");
    println!("cargo:rerun-if-env-changed=LITE_ENGINE_BUNDLE");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let numbers = version.split('-').next().unwrap_or_default().replace('.', ",");
    let macros = [format!("VERSION_TEXT=\"{version}\""), format!("VERSION_NUMBERS={numbers},0"), "SETUP=1".into()];
    embed_resource::compile("../app/res/app.rc", macros).manifest_required().expect("the resources can be compiled");

    let to = PathBuf::from(std::env::var_os("OUT_DIR").expect("a folder for what is made")).join("bundle");
    match std::env::var_os("LITE_ENGINE_BUNDLE").filter(|path| !path.is_empty()) {
        Some(from) => {
            println!("cargo:rerun-if-changed={}", from.to_string_lossy());
            std::fs::copy(from, to).expect("the bundle can be read");
        }
        None => std::fs::write(to, []).expect("there is room for an empty file"),
    }
}
