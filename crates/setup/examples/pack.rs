//! Makes the bundle for the setup out of a folder: `pack <folder> <file>`.

use lite_setup::bundle;
use std::path::Path;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [folder, to] = words.as_slice() else {
        eprintln!("pack <folder> <file>");
        std::process::exit(2);
    };
    let files = bundle::gather(Path::new(folder)).expect("the folder can be read");
    let bundle = bundle::pack(&files).expect("Windows can compress it");
    assert_eq!(bundle::unpack(&bundle).expect("it can be unpacked"), files);
    std::fs::write(to, &bundle).expect("the bundle can be written");
    let all: usize = files.iter().map(|file| file.data.len()).sum();
    println!("{} files, {:.1} MB, packed {:.1} MB", files.len(), all as f64 / 1e6, bundle.len() as f64 / 1e6);
}
