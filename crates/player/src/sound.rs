//! The sound of a video. It only exists while it is to be heard.

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use windows::core::{implement, Result, BSTR};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

const WAITING: u32 = 0;
const READY: u32 = 1;
const FAILED: u32 = 2;

/// Sound and pictures may be this far apart, in seconds, before one is moved.
const APART: f64 = 0.06;

#[implement(IMFMediaEngineNotify)]
struct Ear(Arc<AtomicU32>);

impl IMFMediaEngineNotify_Impl for Ear_Impl {
    fn EventNotify(&self, event: u32, _: usize, _: u32) -> Result<()> {
        match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_CANPLAY => self.0.fetch_max(READY, Ordering::Relaxed),
            // Also if the file has no sound at all.
            MF_MEDIA_ENGINE_EVENT_ERROR => self.0.swap(FAILED, Ordering::Relaxed),
            _ => 0,
        };
        Ok(())
    }
}

pub(crate) struct Sound {
    engine: IMFMediaEngine,
    heard: Arc<AtomicU32>,
    plays: bool,
}

impl Sound {
    pub(crate) fn open(file: &Path) -> Result<Self> {
        let heard = Arc::new(AtomicU32::new(WAITING));
        let ear: IMFMediaEngineNotify = Ear(heard.clone()).into();
        unsafe {
            let mut how = None;
            MFCreateAttributes(&mut how, 1)?;
            let how = how.expect("attributes, as there was no error");
            how.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &ear)?;
            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let engine = factory.CreateInstance(MF_MEDIA_ENGINE_AUDIOONLY.0 as u32, &how)?;
            engine.SetSource(&BSTR::from(file.to_string_lossy().as_ref()))?;
            Ok(Self { engine, heard, plays: false })
        }
    }

    pub(crate) fn failed(&self) -> bool {
        self.heard.load(Ordering::Relaxed) == FAILED
    }

    pub(crate) fn set(&self, volume: u8, speed: f64) {
        unsafe {
            // People hear the difference between quiet sounds better than between loud ones.
            let _ = self.engine.SetVolume((f64::from(volume) / 100.0).powi(2));
            let _ = self.engine.SetDefaultPlaybackRate(speed);
            let _ = self.engine.SetPlaybackRate(speed);
        }
    }

    /// Keeps up with the pictures, which are at `at`. The result is where the sound is, if the
    /// pictures should rather follow it: they can skip without anyone noticing.
    pub(crate) fn follow(&mut self, at: f64) -> Option<f64> {
        if self.heard.load(Ordering::Relaxed) != READY || at < 0.0 {
            return None;
        }
        unsafe {
            if !self.plays {
                self.plays = self.engine.SetCurrentTime(at).and_then(|()| self.engine.Play()).is_ok();
                return None;
            }
            if self.engine.IsSeeking().as_bool() || self.engine.IsEnded().as_bool() {
                return None;
            }
            let heard = self.engine.GetCurrentTime();
            match (heard - at).abs() {
                apart if apart < APART => None,
                apart if apart < 1.0 => Some(heard),
                _ => {
                    let _ = self.engine.SetCurrentTime(at);
                    None
                }
            }
        }
    }

    /// The pictures have begun again.
    pub(crate) fn rewind(&self) {
        if self.plays {
            unsafe {
                let _ = self.engine.SetCurrentTime(0.0);
                let _ = self.engine.Play();
            }
        }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        let _ = unsafe { self.engine.Shutdown() };
    }
}
