//! Compiles the shaders with the compiler that is a part of Windows. The program itself does not
//! need it then.

use std::path::PathBuf;
use windows::core::{s, PCSTR};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};

fn main() {
    println!("cargo:rerun-if-changed=src/picture.hlsl");
    println!("cargo:rerun-if-changed=build.rs");
    let source = std::fs::read("src/picture.hlsl").expect("the shaders are there");
    let to = PathBuf::from(std::env::var_os("OUT_DIR").expect("a folder for what is made"));
    for (name, entry, kind) in [("corner", s!("corner"), s!("vs_4_0")), ("video", s!("video"), s!("ps_4_0")), ("still", s!("still"), s!("ps_4_0"))] {
        let (mut code, mut words) = (None, None);
        unsafe {
            let data = source.as_ptr().cast();
            let done = D3DCompile(data, source.len(), PCSTR::null(), None, None, entry, kind, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut code, Some(&mut words));
            let bytes = |blob: windows::Win32::Graphics::Direct3D::ID3DBlob| {
                std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize()).to_vec()
            };
            if let Err(error) = done {
                panic!("{name}: {error} {}", words.map(|words| String::from_utf8_lossy(&bytes(words)).into_owned()).unwrap_or_default());
            }
            std::fs::write(to.join(name), bytes(code.expect("a shader, as there was no error"))).expect("the shader can be written");
        }
    }
}
