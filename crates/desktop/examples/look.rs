//! Says what Lite Engine sees, without titles or names of programs. Changes nothing.

use lite_desktop::{screens::screens, sight::look};
use std::time::Instant;

fn main() {
    let screens = screens();
    for screen in &screens {
        let (area, work) = (screen.area, screen.work);
        println!("{} {:?} {area:?} without taskbar {work:?} main {} scale {}", screen.name, screen.title, screen.main, screen.scale);
    }
    let begin = Instant::now();
    let world = look(&screens, false, false);
    println!("{:?}, program in front known: {}, in {:?}", world.screens, !world.front.is_empty(), begin.elapsed());
}
