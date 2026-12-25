//! Finds out what the widgets show. Only what is really on the desktop is asked for.

use crate::machine::Drives;
use crate::now::{Cover, Now, Song, Time};
use crate::power::batteries;
use crate::weather::Place;
use crate::sound::Ear;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, Result};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Sessions, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Foundation::{E_ABORT, E_FAIL, FILETIME};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Com::{CoCreateInstance, IStream, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Performance::*;
use windows::Win32::System::SystemInformation::{GetSystemTimeAsFileTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;

/// What somebody wants to know besides the time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    pub loads: bool,
    pub net: bool,
    pub sound: bool,
    pub song: bool,
    pub drives: bool,
    pub batteries: bool,
}

impl Needs {
    pub fn and(self, other: Self) -> Self {
        Self {
            loads: self.loads || other.loads,
            net: self.net || other.net,
            sound: self.sound || other.sound,
            song: self.song || other.song,
            drives: self.drives || other.drives,
            batteries: self.batteries || other.batteries,
        }
    }
}

const SECOND: Duration = Duration::from_millis(990);
const SOON: Duration = Duration::from_millis(300);
/// Batteries do not change fast.
const MINUTE: Duration = Duration::from_secs(60);

fn number(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

#[derive(Default)]
pub struct Sources {
    needs: Needs,
    ear: Ear,
    loads: Option<Loads>,
    net: Option<(u64, u64, Instant)>,
    songs: Option<Songs>,
    drives: Option<Drives>,
    powered: Option<Instant>,
    /// Where somebody wants to know the weather, and who is told that there is an answer.
    places: Vec<Place>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The loads as they were asked for; what is shown follows them softly.
    aim: [f32; 3],
    before: Option<Instant>,
    second: Option<Instant>,
}

impl Sources {
    pub fn set(&mut self, needs: Needs, now: &mut Now) {
        if needs == self.needs {
            return;
        }
        self.needs = needs;
        self.second = None;
        if !needs.sound {
            self.ear = Ear::default();
        }
        if !needs.loads {
            self.loads = None;
        }
        if !needs.net {
            self.net = None;
            now.net = Default::default();
        }
        if !needs.drives {
            self.drives = None;
        }
        if !needs.loads && !needs.drives {
            now.past = Default::default();
        }
        self.powered = None;
        if !needs.song {
            (self.songs, now.song) = (None, Song::default());
        }
    }

    /// `wake` is called from another thread when the weather has changed.
    pub fn set_places(&mut self, places: Vec<Place>, wake: Arc<dyn Fn() + Send + Sync>) {
        (self.places, self.wake) = (places, Some(wake));
    }

    pub fn is_silent(&self) -> bool {
        self.ear.is_silent()
    }

    /// `hears` is false if nobody sees what would be heard.
    pub fn refresh(&mut self, now: &mut Now, hears: bool) {
        let at = Instant::now();
        let past = self.before.replace(at).map_or(Duration::ZERO, |before| at - before);
        now.time = Time::here();
        now.run += past.as_secs_f64().min(5.0);
        if self.needs.sound && hears {
            self.ear.listen(&mut now.bands, past);
        }
        if now.song.plays {
            now.song.at += past.as_secs_f64();
        }
        if self.second.is_none_or(|second| at - second >= SECOND) {
            // What is asked for the first time has nothing yet to be compared with, so the next time is soon.
            let new = self.needs.loads && self.loads.is_none() || self.needs.drives && self.drives.is_none() || self.needs.net && self.net.is_none();
            self.second = if new { at.checked_sub(SECOND - SOON) } else { Some(at) };
            (now.number, now.at) = (now.number + 1, Some(at));
            if self.needs.loads {
                let known = self.loads.is_some();
                self.aim = self.loads.get_or_insert_with(Loads::new).look();
                if known {
                    now.past.iter_mut().zip(self.aim).for_each(|(ring, load)| ring.push(load));
                } else {
                    (self.aim[0], self.aim[2]) = (0.0, 0.0);
                }
            }
            if self.needs.drives {
                let known = self.drives.is_some();
                let busy = self.drives.get_or_insert_with(Drives::default).look().busy;
                if known {
                    now.past[3].push(busy);
                }
            }
            if self.needs.batteries && self.powered.is_none_or(|powered| at - powered >= MINUTE) {
                (self.powered, now.batteries) = (Some(at), batteries());
            }
            if let Some(wake) = self.wake.as_ref().filter(|_| !self.places.is_empty()) {
                now.weather.want(&self.places, wake);
            }
            if self.needs.net {
                self.traffic(now, at);
            }
            if self.needs.song {
                self.songs.get_or_insert_with(Songs::default).look(&mut now.song);
            }
        }
        if self.needs.loads {
            // The first time at once, later like a needle that has some weight.
            let share = if now.loads == [0.0; 3] { 1.0 } else { 1.0 - (-past.as_secs_f32() * 3.2).exp() };
            for (shown, aim) in now.loads.iter_mut().zip(self.aim) {
                *shown += (aim - *shown) * share;
            }
        }
    }

    fn traffic(&mut self, now: &mut Now, at: Instant) {
        let Some((down, up)) = octets() else {
            return;
        };
        if let Some((old_down, old_up, before)) = self.net.replace((down, up, at)) {
            let seconds = (at - before).as_secs_f32().max(0.1);
            let speed = |new: u64, old: u64| new.saturating_sub(old) as f32 / seconds;
            now.net[0].push(speed(down, old_down));
            now.net[1].push(speed(up, old_up));
        }
    }
}

/// What all network cards have received and sent since Windows was started.
pub fn octets() -> Option<(u64, u64)> {
    unsafe {
        let mut table = std::ptr::null_mut();
        GetIfTable2(&mut table).ok().ok()?;
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        // Virtual ones would count everything twice.
        let real = rows.iter().filter(|row| row.InterfaceAndOperStatusFlags._bitfield & 1 != 0 && row.OperStatus == IfOperStatusUp);
        let sum = real.fold((0, 0), |(down, up), row| (down + row.InOctets, up + row.OutOctets));
        FreeMibTable(table.cast());
        Some(sum)
    }
}

/// How busy the processor, the memory and the graphics chip are.
pub struct Loads {
    idle: u64,
    all: u64,
    cpu: f32,
    chip: Option<Chip>,
}

impl Default for Loads {
    fn default() -> Self {
        Self::new()
    }
}

impl Loads {
    pub fn new() -> Self {
        let mut loads = Self { idle: 0, all: 0, cpu: 0.0, chip: Chip::new().ok() };
        loads.processor();
        loads
    }

    fn processor(&mut self) {
        let (mut idle, mut kernel, mut user) = Default::default();
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok() {
            // The time of the kernel has the idle time in it.
            let (idle, all) = (number(idle), number(kernel) + number(user));
            if all > self.all {
                self.cpu = 100.0 * (1.0 - (idle - self.idle) as f32 / (all - self.all) as f32);
            }
            (self.idle, self.all) = (idle, all);
        }
    }

    /// In percent.
    pub fn look(&mut self) -> [f32; 3] {
        self.processor();
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let _ = unsafe { GlobalMemoryStatusEx(&mut memory) };
        [self.cpu, memory.dwMemoryLoad as f32, self.chip.as_mut().map_or(0.0, Chip::look)].map(|load| load.clamp(0.0, 100.0))
    }
}

/// Windows counts how busy every part of the graphics chips is.
struct Chip {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    load: f32,
    /// Asking is the most expensive thing here, so it is done every second time.
    skip: bool,
    /// Windows also counts what the processor draws, as if it was a chip.
    imitations: Vec<String>,
    space: Vec<PDH_FMT_COUNTERVALUE_ITEM_W>,
}

impl Chip {
    fn new() -> Result<Self> {
        let check = |code: u32| if code == 0 { Ok(()) } else { Err(windows::core::Error::from(E_FAIL)) };
        unsafe {
            let mut query = PDH_HQUERY::default();
            check(PdhOpenQueryW(None, 0, &mut query))?;
            let mut chip = Self { query, counter: PDH_HCOUNTER::default(), load: 0.0, skip: false, imitations: crate::machine::imitations(), space: Vec::new() };
            check(PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut chip.counter))?;
            check(PdhCollectQueryData(query))?;
            Ok(chip)
        }
    }

    fn look(&mut self) -> f32 {
        self.skip = !self.skip;
        if self.skip {
            return self.load;
        }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return self.load;
            }
            let (mut size, mut count) = (0, 0);
            PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            // The names stand behind the values in the same piece of memory.
            self.space.resize_with((size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()) + 1, Default::default);
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(self.space.as_mut_ptr())) != 0 {
                return self.load;
            }
            let mut parts: HashMap<String, f64> = HashMap::new();
            for item in &self.space[..count as usize] {
                let value = item.FmtValue.Anonymous.doubleValue;
                if value > 0.0 {
                    // Such as pid_4_luid_0x0_0xC1A2_phys_0_eng_3_engtype_3D: all programs together.
                    let name = item.szName.to_string().unwrap_or_default();
                    let part = name.find("luid").map_or(name.as_str(), |start| &name[start..]);
                    if !self.imitations.iter().any(|imitation| part.starts_with(imitation.as_str())) {
                        *parts.entry(part.to_owned()).or_default() += value;
                    }
                }
            }
            self.load = parts.into_values().fold(0.0, f64::max) as f32;
        }
        self.load
    }
}

impl Drop for Chip {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[derive(Default)]
struct Songs {
    sessions: Option<Sessions>,
    covers: u64,
    /// Turns in which only the position is looked at.
    rest: u8,
}

/// Waits for an answer, but not for long: the program that plays may hang.
macro_rules! soon {
    ($asked:expr) => {{
        let asked = $asked;
        let end = Instant::now() + Duration::from_millis(300);
        while asked.Status()?.0 == 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(3));
        }
        if asked.Status()?.0 == 0 {
            let _ = asked.Cancel();
            return Err(E_ABORT.into());
        }
        asked.GetResults()?
    }};
}

impl Songs {
    fn look(&mut self, song: &mut Song) {
        if self.read(song).is_err() && self.sessions.is_some() {
            // Nothing plays any more.
            *song = Song::default();
            self.rest = 0;
        }
    }

    fn read(&mut self, song: &mut Song) -> Result<()> {
        if self.sessions.is_none() {
            self.sessions = Some(soon!(Sessions::RequestAsync()?));
        }
        let session = self.sessions.as_ref().ok_or(E_FAIL)?.GetCurrentSession()?;
        song.plays = session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
        let line = session.GetTimelineProperties()?;
        let seconds = |ticks: i64| ticks as f64 / 1e7;
        song.length = seconds(line.EndTime()?.Duration - line.StartTime()?.Duration).max(0.0);
        song.at = seconds(line.Position()?.Duration);
        if song.plays {
            // Programs say it only now and then, and when they said it.
            let now = number(unsafe { GetSystemTimeAsFileTime() }) as i64;
            let ago = seconds(now - line.LastUpdatedTime()?.UniversalTime);
            if (0.0..24.0 * 3600.0).contains(&ago) {
                song.at = if song.length > 0.0 { (song.at + ago).min(song.length) } else { song.at + ago };
            }
        }
        if self.rest > 0 {
            self.rest -= 1;
            return Ok(());
        }
        self.rest = 1;
        let about = soon!(session.TryGetMediaPropertiesAsync()?);
        let (title, artist) = (about.Title()?.to_string_lossy(), about.Artist()?.to_string_lossy());
        if (&title, &artist) != (&song.title, &song.artist) {
            self.covers += 1;
            let number = self.covers;
            song.cover = about.Thumbnail().and_then(|picture| cover(&picture, number)).ok().map(Arc::new);
            (song.title, song.artist) = (title, artist);
        }
        Ok(())
    }
}

fn cover(from: &IRandomAccessStreamReference, number: u64) -> Result<Cover> {
    const WIDE: u32 = 192;
    let stream = soon!(from.OpenReadAsync()?);
    unsafe {
        let stream: IStream = CreateStreamOverRandomAccessStream(&stream)?;
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 {
            return Err(E_FAIL.into());
        }
        let scale = (f64::from(WIDE) / f64::from(w.min(h))).min(1.0);
        let size = [w, h].map(|side| ((f64::from(side) * scale).round() as u32).max(1));
        let small = factory.CreateBitmapScaler()?;
        small.Initialize(&frame, size[0], size[1], WICBitmapInterpolationModeFant)?;
        let ready = factory.CreateFormatConverter()?;
        ready.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut pixels = vec![0; (size[0] * size[1] * 4) as usize];
        ready.CopyPixels(std::ptr::null(), size[0] * 4, &mut pixels)?;
        Ok(Cover { number, size: (size[0], size[1]), pixels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_can_be_asked() {
        let mut loads = Loads::new();
        std::thread::sleep(Duration::from_millis(30));
        let [cpu, memory, chip] = loads.look();
        assert!((0.0..=100.0).contains(&cpu) && memory > 1.0 && (0.0..=100.0).contains(&chip));
        assert!(octets().is_some());
    }

    #[test]
    fn only_what_is_needed_is_kept() {
        let (mut sources, mut now) = (Sources::default(), Now::default());
        sources.set(Needs { net: true, ..Needs::default() }, &mut now);
        sources.refresh(&mut now, true);
        assert!(sources.net.is_some() && sources.loads.is_none() && sources.songs.is_none());
        now.net[0].push(1.0);
        sources.set(Needs::default(), &mut now);
        assert!(sources.net.is_none() && now.net[0].count() == 0);
    }
}
