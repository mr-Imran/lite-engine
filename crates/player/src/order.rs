//! Plays every video in the folder `LITE_ENGINE_VIDEOS` once, without a window. Nothing is tested if
//! there is no such folder: test videos do not belong into the repository.

use crate::gpu::Gpu;
use crate::video::{Next, Video};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::MediaFoundation::{MFStartup, MFSTARTUP_LITE, MF_VERSION};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[test]
fn all_pictures_come_in_their_order() {
    let Some(folder) = std::env::var_os("LITE_ENGINE_VIDEOS") else {
        return;
    };
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        MFStartup(MF_VERSION, MFSTARTUP_LITE).unwrap();
    }
    let gpu = Gpu::of(HWND::default()).unwrap();
    for file in std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
        let mut video = match Video::open(&file, &gpu) {
            Ok(video) => video,
            Err(error) => {
                println!("{file:?} cannot be opened: {error}");
                continue;
            }
        };
        let (mut times, mut wrong) = (Vec::<f64>::new(), 0);
        loop {
            match video.next().unwrap() {
                Next::Picture(picture) => {
                    wrong += usize::from(times.last().is_some_and(|last| picture.at < *last));
                    times.push(picture.at);
                }
                Next::End => break,
                Next::Nothing => {}
            }
        }
        println!("{:?}: {} pictures, {wrong} out of order, short way {}", file.file_name(), times.len(), video.short());
        assert_eq!(wrong, 0);
    }
}
