//! The drives, how warm everything is, and facts about the parts of the computer.
//!
//! Windows gives the temperature of the processor only to drivers. What it tells everybody are those
//! of the graphics chips, one of which may be a part of the processor, and those of the drives.

use std::time::{Duration, Instant};
use windows::core::{w, Owned, HSTRING, PCWSTR};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, LUID};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::IO::DeviceIoControl;

/// Drives and chips may come and go.
const LOOK_AGAIN: Duration = Duration::from_secs(30);

/// Asks a device something.
fn ask<T: Default>(device: HANDLE, what: u32, about: Option<&[u32]>) -> Option<T> {
    let mut answer = T::default();
    let (from, long) = about.map_or((None, 0), |about| (Some(about.as_ptr().cast()), size_of_val(about) as u32));
    let into = Some((&raw mut answer).cast());
    unsafe { DeviceIoControl(device, what, from, long, into, size_of::<T>() as u32, Some(&mut 0), None) }.ok()?;
    Some(answer)
}

struct Drive {
    device: Owned<HANDLE>,
    before: Option<DISK_PERFORMANCE>,
}

/// What the drives do, all together.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Work {
    /// Of the drive that has the most to do, in percent.
    pub busy: f32,
    /// In bytes per second.
    pub read: f32,
    pub write: f32,
}

#[derive(Default)]
pub struct Drives {
    drives: Vec<Drive>,
    searched: Option<Instant>,
}

/// Every drive of the computer that is there, by its number. Opened without any rights, which is
/// enough for asking how it is.
fn drives() -> impl Iterator<Item = (u32, Owned<HANDLE>)> {
    (0..16).filter_map(|index| {
        let name = HSTRING::from(format!("\\\\.\\PhysicalDrive{index}"));
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let opened = unsafe { CreateFileW(&name, 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) };
        opened.ok().map(|device| (index, unsafe { Owned::new(device) }))
    })
}

impl Drives {
    pub fn look(&mut self) -> Work {
        if self.searched.is_none_or(|at| at.elapsed() > LOOK_AGAIN) && (self.drives.is_empty() || self.searched.is_some()) {
            let fresh: Vec<Drive> = drives().map(|(_, device)| Drive { device, before: None }).collect();
            // The same ones go on counting from where they were.
            if fresh.len() != self.drives.len() {
                self.drives = fresh;
            }
            self.searched = Some(Instant::now());
        }
        let mut work = Work::default();
        for drive in &mut self.drives {
            let Some(now) = ask::<DISK_PERFORMANCE>(*drive.device, IOCTL_DISK_PERFORMANCE, None) else {
                continue;
            };
            if let Some(before) = drive.before.replace(now) {
                // Windows counts in steps of 100 nanoseconds.
                let past = (now.QueryTime - before.QueryTime) as f32;
                if past > 0.0 {
                    let speed = |new: i64, old: i64| (new - old).max(0) as f32 * 1e7 / past;
                    work.read += speed(now.BytesRead, before.BytesRead);
                    work.write += speed(now.BytesWritten, before.BytesWritten);
                    let idle = (now.IdleTime - before.IdleTime) as f32 / past;
                    work.busy = work.busy.max(100.0 * (1.0 - idle).clamp(0.0, 1.0));
                }
            }
        }
        work
    }
}

/// What a sensor sits in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The graphics part of a processor. It is as warm as the rest of it.
    Processor,
    Graphics,
    Drive,
}

enum Line {
    Chip(u32),
    Drive(Owned<HANDLE>),
}

pub struct Sensor {
    pub name: String,
    pub place: Place,
    /// In degrees Celsius.
    pub heat: Option<f32>,
    line: Line,
}

impl Sensor {
    fn look(&mut self) {
        let heat = match &self.line {
            Line::Chip(chip) => {
                let mut about = D3DKMT_ADAPTER_PERFDATA::default();
                tell(*chip, KMTQAITYPE_ADAPTERPERFDATA, &mut about).then_some(about.Temperature as f32 / 10.0)
            }
            Line::Drive(device) => {
                let about = [StorageDeviceTemperatureProperty.0 as u32, PropertyStandardQuery.0 as u32, 0];
                let heat = ask::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>(**device, IOCTL_STORAGE_QUERY_PROPERTY, Some(&about));
                heat.filter(|heat| heat.InfoCount > 0).map(|heat| f32::from(heat.TemperatureInfo[0].Temperature))
            }
        };
        // Chips that sleep, and drives that do not know, say zero.
        self.heat = heat.filter(|heat| (1.0..150.0).contains(heat));
    }
}

/// Fills `into` with what the driver of a graphics chip says.
fn tell<T>(chip: u32, what: KMTQUERYADAPTERINFOTYPE, into: &mut T) -> bool {
    let mut about =
        D3DKMT_QUERYADAPTERINFO { hAdapter: chip, Type: what, pPrivateDriverData: (into as *mut T).cast(), PrivateDriverDataSize: size_of::<T>() as u32 };
    unsafe { D3DKMTQueryAdapterInfo(&mut about) }.is_ok()
}

fn words(letters: &[u16]) -> String {
    let end = letters.iter().position(|letter| *letter == 0).unwrap_or(letters.len());
    String::from_utf16_lossy(&letters[..end]).trim().to_owned()
}

/// A graphics chip that really is one.
struct Chip {
    handle: u32,
    luid: LUID,
    name: String,
    in_processor: bool,
    /// Memory of its own, in bytes.
    memory: u64,
}

/// Everything that Windows can draw with. Their handles have to be given back with [`close`].
fn adapters() -> Vec<D3DKMT_ADAPTERINFO> {
    let mut all = [D3DKMT_ADAPTERINFO::default(); 16];
    let mut about = D3DKMT_ENUMADAPTERS2 { NumAdapters: all.len() as u32, pAdapters: all.as_mut_ptr() };
    let known = unsafe { D3DKMTEnumAdapters2(&mut about) }.is_ok();
    all[..if known { about.NumAdapters as usize } else { 0 }].to_vec()
}

/// Bit 2 is for what only the processor calculates, bit 5 for a chip that is a part of it.
fn adapter_kind(adapter: &D3DKMT_ADAPTERINFO) -> Option<u32> {
    let mut kind = 0u32;
    tell(adapter.hAdapter, KMTQAITYPE_ADAPTERTYPE, &mut kind).then_some(kind)
}

/// How the counters of Windows call those that are no chips: the processor does their work.
pub(crate) fn imitations() -> Vec<String> {
    let all = adapters().into_iter().filter_map(|one| {
        let kind = adapter_kind(&one);
        close(one.hAdapter);
        kind.filter(|kind| kind & 0b100 != 0).map(|_| format!("luid_0x{:08X}_0x{:08X}_", one.AdapterLuid.HighPart, one.AdapterLuid.LowPart))
    });
    all.collect()
}

/// Their handles have to be given back with [`close`].
fn chips() -> Vec<Chip> {
    let known = adapters().into_iter().filter_map(|one| {
        let (mut name, mut size) = (D3DKMT_ADAPTERREGISTRYINFO::default(), D3DKMT_SEGMENTSIZEINFO::default());
        let kind = adapter_kind(&one).unwrap_or(0b100);
        let real = kind & 0b100 == 0;
        if !real || !tell(one.hAdapter, KMTQAITYPE_ADAPTERREGISTRYINFO, &mut name) {
            close(one.hAdapter);
            return None;
        }
        tell(one.hAdapter, KMTQAITYPE_GETSEGMENTSIZE, &mut size);
        Some(Chip {
            handle: one.hAdapter,
            luid: one.AdapterLuid,
            name: words(&name.AdapterString),
            in_processor: kind & 0b10_0000 != 0,
            memory: size.DedicatedVideoMemorySize,
        })
    });
    known.collect()
}

fn close(chip: u32) {
    let _ = unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: chip }) };
}

/// All sensors that Windows lets us see.
#[derive(Default)]
pub struct Heat {
    pub sensors: Vec<Sensor>,
    searched: Option<Instant>,
}

impl Heat {
    /// Asks the chips, which costs next to nothing, and says how warm the warmest one is. The drives
    /// need ten thousand times as long to answer, so they are only asked if somebody looks at them.
    pub fn look(&mut self, drives: bool) -> Option<f32> {
        if self.searched.is_none_or(|at| at.elapsed() > LOOK_AGAIN) {
            self.search();
        }
        for sensor in &mut self.sensors {
            if sensor.place != Place::Drive || drives {
                sensor.look();
            }
        }
        let chips = self.sensors.iter().filter(|sensor| sensor.place != Place::Drive);
        chips.filter_map(|sensor| sensor.heat).reduce(f32::max)
    }

    fn search(&mut self) {
        // What the drives said last is still true enough.
        let known: Vec<(String, Option<f32>)> = self.sensors.iter().map(|sensor| (sensor.name.clone(), sensor.heat)).collect();
        self.end();
        let of_chip = |chip: Chip| {
            let place = if chip.in_processor { Place::Processor } else { Place::Graphics };
            Sensor { name: chip.name, place, heat: None, line: Line::Chip(chip.handle) }
        };
        self.sensors = chips().into_iter().map(of_chip).collect();
        self.sensors.extend(drives().map(|(index, device)| {
            let name = model(*device).unwrap_or_else(|| format!("Drive {}", index + 1));
            let heat = known.iter().find(|known| known.0 == name).and_then(|known| known.1);
            Sensor { name, place: Place::Drive, heat, line: Line::Drive(device) }
        }));
        // The processor first.
        self.sensors.sort_by_key(|sensor| sensor.place as u8);
        self.searched = Some(Instant::now());
    }

    fn end(&mut self) {
        for sensor in self.sensors.drain(..) {
            if let Line::Chip(chip) = sensor.line {
                close(chip);
            }
        }
    }
}

impl Drop for Heat {
    fn drop(&mut self) {
        self.end();
    }
}

/// How the maker calls a drive.
fn model(device: HANDLE) -> Option<String> {
    #[repr(C, align(8))]
    struct Room([u8; 1024]);
    impl Default for Room {
        fn default() -> Self {
            Self([0; 1024])
        }
    }
    let about = [StorageDeviceProperty.0 as u32, PropertyStandardQuery.0 as u32, 0];
    let room = ask::<Room>(device, IOCTL_STORAGE_QUERY_PROPERTY, Some(&about))?.0;
    // Where the name begins stands in the description itself.
    let at = u32::from_ne_bytes(room[16..20].try_into().ok()?) as usize;
    let name = room.get(at..).filter(|_| at > 0)?;
    let end = name.iter().position(|letter| *letter == 0)?;
    let name = String::from_utf8_lossy(&name[..end]).trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// A graphics chip and its memory, in bytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub name: String,
    pub used: u64,
    pub all: u64,
    pub in_processor: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Volume {
    pub letter: char,
    pub name: String,
    pub used: u64,
    pub all: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Memory {
    pub used: u64,
    pub all: u64,
    pub cached: u64,
    pub committed: u64,
    pub limit: u64,
}

/// A sensor as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Warmth {
    pub name: String,
    pub place: Place,
    pub heat: Option<f32>,
}

/// What does not change every second.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub processor: String,
    pub threads: usize,
    /// In gigahertz.
    pub speed: f32,
    pub processes: u32,
    pub strands: u32,
    pub handles: u32,
    pub since: Duration,
    pub memory: Memory,
    pub cards: Vec<Card>,
    pub volumes: Vec<Volume>,
    pub sensors: Vec<Warmth>,
}

/// Finds out the facts. Nobody asks for them unless they can be seen.
pub struct Survey {
    base: f32,
    counts: Option<Counts>,
    heat: Heat,
    pub facts: Facts,
}

/// What only the counters of Windows know.
struct Counts {
    query: PDH_HQUERY,
    speed: PDH_HCOUNTER,
    memory: PDH_HCOUNTER,
    space: Vec<PDH_FMT_COUNTERVALUE_ITEM_W>,
    chips: Vec<LUID>,
}

impl Counts {
    fn new() -> Option<Self> {
        let mut counts = Self { query: PDH_HQUERY::default(), speed: PDH_HCOUNTER::default(), memory: PDH_HCOUNTER::default(), space: Vec::new(), chips: Vec::new() };
        unsafe {
            if PdhOpenQueryW(None, 0, &mut counts.query) != 0 {
                return None;
            }
            PdhAddEnglishCounterW(counts.query, w!("\\Processor Information(_Total)\\% Processor Performance"), 0, &mut counts.speed);
            PdhAddEnglishCounterW(counts.query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut counts.memory);
            PdhCollectQueryData(counts.query);
        }
        Some(counts)
    }

    /// How much faster than usual the processor runs.
    fn speed(&self) -> Option<f32> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        let known = unsafe { PdhGetFormattedCounterValue(self.speed, PDH_FMT(PDH_FMT_DOUBLE.0 | NO_CAP), None, &mut value) } == 0;
        known.then(|| unsafe { value.Anonymous.doubleValue } as f32 / 100.0).filter(|share| *share > 0.0)
    }

    fn used(&mut self, cards: &mut [Card]) {
        unsafe {
            let (mut size, mut count) = (0, 0);
            PdhGetFormattedCounterArrayW(self.memory, PDH_FMT_LARGE, &mut size, &mut count, None);
            self.space.resize_with((size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()) + 1, Default::default);
            if PdhGetFormattedCounterArrayW(self.memory, PDH_FMT_LARGE, &mut size, &mut count, Some(self.space.as_mut_ptr())) != 0 {
                return;
            }
            for item in &self.space[..count as usize] {
                // Such as luid_0x00000000_0x0000C98D_phys_0.
                let name = item.szName.to_string().unwrap_or_default().to_ascii_lowercase();
                let known = self.chips.iter().position(|chip| name.contains(&format!("0x{:08x}_0x{:08x}", chip.HighPart, chip.LowPart)));
                if let Some(card) = known.and_then(|index| cards.get_mut(index)) {
                    card.used = item.FmtValue.Anonymous.largeValue.max(0) as u64;
                }
            }
        }
    }
}

impl Drop for Counts {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// PDH_FMT_NOCAP100, which is only in a header of the SDK: more than 100 percent is possible.
const NO_CAP: u32 = 0x8000;

const PROCESSOR: PCWSTR = w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");

impl Default for Survey {
    fn default() -> Self {
        Self::new()
    }
}

impl Survey {
    pub fn new() -> Self {
        let (mut name, mut size) = ([0u16; 128], 256u32);
        let known = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, PROCESSOR, w!("ProcessorNameString"), RRF_RT_REG_SZ, None, Some(name.as_mut_ptr().cast()), Some(&mut size)) };
        let (mut mega, mut size) = (0u32, 4u32);
        let _ = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, PROCESSOR, w!("~MHz"), RRF_RT_REG_DWORD, None, Some((&raw mut mega).cast()), Some(&mut size)) };
        let mut counts = Counts::new();
        let cards = chips().into_iter().map(|chip| {
            close(chip.handle);
            if let Some(counts) = &mut counts {
                counts.chips.push(chip.luid);
            }
            Card { name: chip.name, used: 0, all: chip.memory, in_processor: chip.in_processor }
        });
        let facts = Facts {
            processor: if known == ERROR_SUCCESS { words(&name) } else { String::new() },
            threads: std::thread::available_parallelism().map_or(1, usize::from),
            speed: mega as f32 / 1000.0,
            cards: cards.collect(),
            ..Facts::default()
        };
        let mut survey = Self { base: facts.speed, counts, heat: Heat::default(), facts };
        survey.look(false);
        survey
    }

    /// `drives` is whether somebody wants to know how warm they are.
    pub fn look(&mut self, drives: bool) {
        let facts = &mut self.facts;
        let mut about = PERFORMANCE_INFORMATION::default();
        if unsafe { GetPerformanceInfo(&mut about, size_of::<PERFORMANCE_INFORMATION>() as u32) }.is_ok() {
            let bytes = |pages: usize| (pages * about.PageSize) as u64;
            facts.memory = Memory {
                used: bytes(about.PhysicalTotal - about.PhysicalAvailable),
                all: bytes(about.PhysicalTotal),
                cached: bytes(about.SystemCache),
                committed: bytes(about.CommitTotal),
                limit: bytes(about.CommitLimit),
            };
            (facts.processes, facts.strands, facts.handles) = (about.ProcessCount, about.ThreadCount, about.HandleCount);
        }
        facts.since = Duration::from_millis(unsafe { GetTickCount64() });
        if let Some(counts) = &mut self.counts {
            unsafe { PdhCollectQueryData(counts.query) };
            if let Some(share) = counts.speed() {
                facts.speed = self.base * share;
            }
            counts.used(&mut facts.cards);
        }
        volumes(&mut facts.volumes);
        self.heat.look(drives);
        facts.sensors.clear();
        facts.sensors.extend(self.heat.sensors.iter().map(|sensor| Warmth { name: sensor.name.clone(), place: sensor.place, heat: sensor.heat }));
    }
}

/// The drives with letters that belong to the computer. Others may be slow to answer.
fn volumes(into: &mut Vec<Volume>) {
    into.clear();
    let letters = unsafe { GetLogicalDrives() };
    for index in (0..26).filter(|index| letters >> index & 1 == 1) {
        let letter = (b'A' + index) as char;
        let root = [u16::from(b'A' + index), u16::from(b':'), u16::from(b'\\'), 0];
        let root = PCWSTR(root.as_ptr());
        let (mut free, mut all, mut name) = (0, 0, [0u16; 64]);
        unsafe {
            if GetDriveTypeW(root) != 3 || GetDiskFreeSpaceExW(root, None, Some(&mut all), Some(&mut free)).is_err() || all == 0 {
                continue;
            }
            let _ = GetVolumeInformationW(root, Some(&mut name), None, None, None, None);
        }
        into.push(Volume { letter, name: words(&name), used: all - free, all });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_has_a_processor_memory_and_drives() {
        let facts = Survey::new().facts;
        assert!(!facts.processor.is_empty() && facts.speed > 0.1 && facts.processes > 5 && facts.strands > facts.processes);
        assert!(facts.memory.used > 0 && facts.memory.used < facts.memory.all && facts.memory.committed <= facts.memory.limit);
        assert!(facts.volumes.iter().any(|volume| volume.letter == 'C') && facts.volumes.iter().all(|volume| volume.used <= volume.all));
    }

    #[test]
    fn drives_say_how_busy_they_are() {
        let mut drives = Drives::default();
        assert_eq!(drives.look(), Work::default(), "there is nothing to compare with yet");
        std::thread::sleep(Duration::from_millis(40));
        let work = drives.look();
        assert!((0.0..=100.0).contains(&work.busy) && work.read >= 0.0 && work.write >= 0.0);
    }

    /// Where the tests run on another computer there may be no sensor at all.
    #[test]
    fn temperatures_are_plausible_or_missing() {
        let mut heat = Heat::default();
        let warmest = heat.look(true);
        assert_eq!(warmest.is_some(), heat.sensors.iter().any(|sensor| sensor.place != Place::Drive && sensor.heat.is_some()));
        for sensor in &heat.sensors {
            assert!(!sensor.name.is_empty() && sensor.heat.is_none_or(|heat| (1.0..150.0).contains(&heat)));
        }
    }

    /// For looking at it: cargo test -p lite-sources -- --ignored --nocapture
    #[test]
    #[ignore]
    fn what_this_computer_says() {
        let (mut loads, mut drives, mut heat, mut facts) = (crate::Loads::new(), Drives::default(), Heat::default(), Survey::new());
        let cost = |name: &str, work: &mut dyn FnMut()| {
            work();
            let begin = Instant::now();
            (0..20).for_each(|_| work());
            println!("{name:>8}: {:.3} ms", begin.elapsed().as_secs_f64() * 50.0);
        };
        cost("loads", &mut || _ = loads.look());
        cost("network", &mut || _ = crate::octets());
        cost("drives", &mut || _ = drives.look());
        cost("chips", &mut || _ = heat.look(false));
        cost("warmth", &mut || _ = heat.look(true));
        cost("facts", &mut || facts.look(false));
        let facts = facts.facts;
        heat.sensors.iter().for_each(|sensor| println!("{:?} {} {:?}", sensor.place, sensor.name, sensor.heat));
        println!("{} | {} threads | {:.2} GHz | {:?}", facts.processor, facts.threads, facts.speed, facts.memory);
        println!("{:?}\n{} volumes", facts.cards, facts.volumes.len());
    }
}
