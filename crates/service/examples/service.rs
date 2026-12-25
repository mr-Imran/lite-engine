//! The service alone, without the window that belongs to it.

fn main() -> windows::core::Result<()> {
    let home = lite_core::home::Home::find().expect("a place for the files");
    println!("{}", home.folder().display());
    lite_service::run(home, |words| println!("open {words:?}"))
}
