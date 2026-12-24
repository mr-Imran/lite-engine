//! Listens to what the speakers play and sorts it from low to high.

use crate::now::BANDS;
use std::f32::consts::{PI, TAU};
use std::time::{Duration, Instant};
use windows::core::{Result, GUID};
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

const COUNT: usize = 2048;
/// Lowest and highest tone, in hertz.
const RANGE: (f32, f32) = (42.0, 14_000.0);
/// From where to where it is loud, in decibels.
const LOUD: (f32, f32) = (-66.0, -14.0);
/// How often to look whether the sound goes to another device now.
const LOOK: Duration = Duration::from_secs(2);

const FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

struct Line {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    device: String,
    channels: usize,
    rate: f32,
    float: bool,
}

#[derive(Default)]
pub(crate) struct Ear {
    line: Option<Line>,
    looked: Option<Instant>,
    /// The last sounds, the newest at the end.
    past: Vec<f32>,
    /// When something came last.
    came: Option<Instant>,
    heard: Option<Instant>,
}

fn speakers() -> Result<(IMMDevice, String)> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let name = device.GetId()?;
        let text = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.0.cast()));
        Ok((device, text))
    }
}

impl Line {
    fn open((device, name): (IMMDevice, String)) -> Result<Self> {
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = client.GetMixFormat()?;
            let about = format.read_unaligned();
            let wide = u32::from(about.wFormatTag) == WAVE_FORMAT_EXTENSIBLE_TAG;
            let float = u32::from(about.wFormatTag) == FLOAT_TAG
                || wide && { (*format.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat } == FLOAT;
            let known = float && about.wBitsPerSample == 32 || !float && about.wBitsPerSample == 16;
            // A fifth of a second; it is emptied thirty times in a second.
            let started = if known {
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, format, None)
            } else {
                Err(E_NOTIMPL.into())
            };
            CoTaskMemFree(Some(format.cast()));
            started?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Self { client, capture, device: name, channels: usize::from(about.nChannels.max(1)), rate: about.nSamplesPerSec as f32, float })
        }
    }

    /// Moves what has come since the last time to `past`. How much that was.
    fn take(&self, past: &mut Vec<f32>) -> Result<usize> {
        let mut all = 0;
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                let values = count as usize * self.channels;
                let share = 1.0 / self.channels as f32;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    past.extend(std::iter::repeat_n(0.0, count as usize));
                } else if self.float {
                    let values = std::slice::from_raw_parts(data.cast::<f32>(), values);
                    past.extend(values.chunks_exact(self.channels).map(|all| all.iter().sum::<f32>() * share));
                } else {
                    let values = std::slice::from_raw_parts(data.cast::<i16>(), values);
                    past.extend(values.chunks_exact(self.channels).map(|all| all.iter().map(|value| f32::from(*value)).sum::<f32>() * share / 32768.0));
                }
                self.capture.ReleaseBuffer(count)?;
                all += count as usize;
            }
        }
        Ok(all)
    }
}

const WAVE_FORMAT_EXTENSIBLE_TAG: u32 = 0xFFFE;
const FLOAT_TAG: u32 = 3;

impl Drop for Line {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

impl Ear {
    /// Brings `bands` up to date. `past` is how long ago the last time was.
    pub(crate) fn listen(&mut self, bands: &mut [f32; BANDS], past: Duration) {
        let now = Instant::now();
        if self.looked.is_none_or(|looked| now - looked > LOOK) {
            self.looked = Some(now);
            // Headphones may have been plugged in, or everything was started again.
            match speakers() {
                Ok(found) if self.line.as_ref().is_none_or(|line| line.device != found.1) => self.line = Line::open(found).ok(),
                Ok(_) => {}
                Err(_) => self.line = None,
            }
        }
        let Some(line) = &self.line else {
            fall(bands, &[0.0; BANDS], past);
            return;
        };
        match line.take(&mut self.past) {
            Ok(0) => {}
            Ok(_) => self.came = Some(now),
            Err(_) => (self.line, self.looked) = (None, Some(now)),
        }
        // If nothing plays, nothing comes at all.
        if self.came.is_none_or(|came| now - came > Duration::from_millis(120)) {
            self.past.clear();
        }
        self.past.drain(..self.past.len().saturating_sub(COUNT));
        let rate = self.line.as_ref().map_or(48_000.0, |line| line.rate);
        let loud = if self.past.len() == COUNT { sorted(&self.past, rate) } else { [0.0; BANDS] };
        if loud.iter().any(|band| *band > 0.01) {
            self.heard = Some(now);
        }
        fall(bands, &loud, past);
    }

    /// Nothing was to be heard for a while, so there is nothing to move.
    pub(crate) fn is_silent(&self) -> bool {
        self.heard.is_none_or(|heard| heard.elapsed() > Duration::from_millis(1500))
    }
}

/// Up at once, down slowly. That is what the eye expects.
fn fall(bands: &mut [f32; BANDS], to: &[f32; BANDS], past: Duration) {
    let seconds = past.as_secs_f32().min(0.2);
    let (up, down) = (1.0 - (-seconds * 26.0).exp(), 1.0 - (-seconds * 6.5).exp());
    for (band, to) in bands.iter_mut().zip(to) {
        *band += (to - *band) * if to > band { up } else { down };
        if *band < 0.002 {
            *band = 0.0;
        }
    }
}

/// How loud each band is, from 0 to 1.
fn sorted(sound: &[f32], rate: f32) -> [f32; BANDS] {
    let window = |index: usize| 0.5 - 0.5 * (TAU * index as f32 / COUNT as f32).cos();
    let mut parts: Vec<(f32, f32)> = sound.iter().enumerate().map(|(index, value)| (value * window(index), 0.0)).collect();
    transform(&mut parts);
    let one = rate / COUNT as f32;
    let edge = |band: usize| RANGE.0 * (RANGE.1 / RANGE.0).powf(band as f32 / BANDS as f32);
    std::array::from_fn(|band| {
        let from = (edge(band) / one).round().max(1.0) as usize;
        let to = ((edge(band + 1) / one).round() as usize).clamp(from + 1, COUNT / 2);
        let strongest = parts[from.min(COUNT / 2 - 1)..to].iter().map(|(re, im)| re * re + im * im).fold(0.0, f32::max);
        let decibel = 10.0 * (strongest / (COUNT as f32 / 4.0).powi(2)).max(1e-12).log10();
        // High tones are weaker in all music, but sound just as loud.
        let raised = decibel + 14.0 * band as f32 / BANDS as f32;
        ((raised - LOUD.0) / (LOUD.1 - LOUD.0)).clamp(0.0, 1.0)
    })
}

/// The fast Fourier transform, in place, for a power of two.
fn transform(parts: &mut [(f32, f32)]) {
    let count = parts.len();
    let mut other = 0;
    for index in 1..count {
        let mut bit = count >> 1;
        while other & bit != 0 {
            other ^= bit;
            bit >>= 1;
        }
        other |= bit;
        if index < other {
            parts.swap(index, other);
        }
    }
    let mut length = 2;
    while length <= count {
        let (sin, cos) = (-2.0 * PI / length as f32).sin_cos();
        for group in parts.chunks_exact_mut(length) {
            let (mut re, mut im) = (1.0f32, 0.0f32);
            let (first, second) = group.split_at_mut(length / 2);
            for (one, two) in first.iter_mut().zip(second) {
                let turned = (two.0 * re - two.1 * im, two.0 * im + two.1 * re);
                *two = (one.0 - turned.0, one.1 - turned.1);
                *one = (one.0 + turned.0, one.1 + turned.1);
                (re, im) = (re * cos - im * sin, re * sin + im * cos);
            }
        }
        length *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hertz: f32, loud: f32) -> Vec<f32> {
        (0..COUNT).map(|index| loud * (TAU * hertz * index as f32 / 48_000.0).sin()).collect()
    }

    fn loudest(bands: &[f32; BANDS]) -> usize {
        (0..BANDS).max_by(|one, other| bands[*one].total_cmp(&bands[*other])).unwrap()
    }

    #[test]
    fn low_tones_are_on_the_left_and_high_ones_on_the_right() {
        let places: Vec<usize> = [60.0, 400.0, 2_000.0, 9_000.0].iter().map(|hertz| loudest(&sorted(&tone(*hertz, 0.1), 48_000.0))).collect();
        assert!(places.windows(2).all(|pair| pair[0] < pair[1]), "{places:?}");
        assert!(places[0] < 4 && places[3] > 20, "{places:?}");
    }

    #[test]
    fn louder_is_higher_and_silence_is_nothing() {
        let high = |loud| sorted(&tone(1_000.0, loud), 48_000.0).into_iter().fold(0.0, f32::max);
        assert!(high(0.2) > high(0.01) && high(0.01) > high(0.001));
        assert_eq!(sorted(&[0.0; COUNT], 48_000.0), [0.0; BANDS]);
    }

    #[test]
    fn bands_fall_to_nothing() {
        let mut bands = [1.0; BANDS];
        (0..60).for_each(|_| fall(&mut bands, &[0.0; BANDS], Duration::from_millis(33)));
        assert_eq!(bands, [0.0; BANDS]);
    }
}
