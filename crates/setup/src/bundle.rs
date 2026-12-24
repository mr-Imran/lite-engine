//! All files of the program in one, compressed by Windows (LZMS). That needs no library of our own
//! and is about as small as 7-Zip.
//!
//! It is the SHA-256 of what follows when it is unpacked, and then for every file: the length of its
//! name, its name, its length, and what is in it.

use lite_ui::hash;
use std::path::{Component, Path, PathBuf};
use windows::core::{Error, Result};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Storage::Compression::*;

/// More than this is not ours.
const MOST: usize = 1 << 30;
/// So much is looked at at once: the more, the smaller.
static BLOCK: u32 = 64 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Inside of the folder of the program.
    pub name: PathBuf,
    pub data: Vec<u8>,
}

fn damaged() -> Error {
    Error::new(E_INVALIDARG, "The setup is damaged. Please load it again.")
}

/// A name that cannot lead out of the folder.
fn is_inside(name: &Path) -> bool {
    name.components().count() > 0 && name.components().all(|part| matches!(part, Component::Normal(name) if !name.to_string_lossy().contains(':')))
}

pub fn pack(files: &[File]) -> Result<Vec<u8>> {
    let mut plain = Vec::new();
    for file in files {
        let name = file.name.to_string_lossy().replace('\\', "/");
        plain.extend((name.len() as u32).to_le_bytes());
        plain.extend(name.as_bytes());
        plain.extend((file.data.len() as u64).to_le_bytes());
        plain.extend(&file.data);
    }
    let mut all = hash::of(&plain)?.to_vec();
    unsafe {
        let mut tool = COMPRESSOR_HANDLE::default();
        CreateCompressor(COMPRESS_ALGORITHM_LZMS, None, &mut tool)?;
        let done = SetCompressorInformation(tool, COMPRESS_INFORMATION_CLASS_BLOCK_SIZE, (&raw const BLOCK).cast(), size_of::<u32>()).and_then(|()| {
            let mut size = 0;
            // The first time only says how much room it needs at most.
            let _ = Compress(tool, Some(plain.as_ptr().cast()), plain.len(), None, 0, &mut size);
            let mut packed = vec![0u8; size];
            Compress(tool, Some(plain.as_ptr().cast()), plain.len(), Some(packed.as_mut_ptr().cast()), packed.len(), &mut size)?;
            packed.truncate(size);
            Ok(packed)
        });
        let _ = CloseCompressor(tool);
        all.extend(done?);
    }
    Ok(all)
}

pub fn unpack(bundle: &[u8]) -> Result<Vec<File>> {
    let (sum, packed) = bundle.split_first_chunk::<32>().ok_or_else(damaged)?;
    let plain = unsafe {
        let mut tool = DECOMPRESSOR_HANDLE::default();
        CreateDecompressor(COMPRESS_ALGORITHM_LZMS, None, &mut tool)?;
        let (data, mut size) = (Some(packed.as_ptr().cast()), 0);
        let _ = Decompress(tool, data, packed.len(), None, 0, Some(&mut size));
        let done = if (1..=MOST).contains(&size) {
            let mut plain = vec![0u8; size];
            Decompress(tool, data, packed.len(), Some(plain.as_mut_ptr().cast()), plain.len(), Some(&mut size)).map(|()| plain)
        } else {
            Err(damaged())
        };
        let _ = CloseDecompressor(tool);
        done.map_err(|_| damaged())?
    };
    if hash::of(&plain)? != *sum {
        return Err(damaged());
    }
    let (mut rest, mut files) = (plain.as_slice(), Vec::new());
    let mut take = |count: usize| {
        let (piece, more) = rest.split_at_checked(count).ok_or_else(damaged)?;
        rest = more;
        Ok::<_, Error>((piece, more.is_empty()))
    };
    loop {
        let length = u32::from_le_bytes(take(4)?.0.try_into().map_err(|_| damaged())?);
        let name = PathBuf::from(String::from_utf8_lossy(take(length as usize)?.0).into_owned());
        let size = u64::from_le_bytes(take(8)?.0.try_into().map_err(|_| damaged())?);
        let (data, last) = take(usize::try_from(size).map_err(|_| damaged())?)?;
        if !is_inside(&name) {
            return Err(damaged());
        }
        files.push(File { name, data: data.to_vec() });
        if last {
            return Ok(files);
        }
    }
}

/// Everything in a folder, with the folders in it.
pub fn gather(folder: &Path) -> std::io::Result<Vec<File>> {
    let (mut files, mut open) = (Vec::new(), vec![folder.to_owned()]);
    while let Some(now) = open.pop() {
        for entry in std::fs::read_dir(now)? {
            let path = entry?.path();
            if path.is_dir() {
                open.push(path);
            } else {
                let name = path.strip_prefix(folder).unwrap_or(&path).to_owned();
                files.push(File { name, data: std::fs::read(&path)? });
            }
        }
    }
    files.sort_by(|one, other| one.name.cmp(&other.name));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, data: &[u8]) -> File {
        File { name: name.into(), data: data.to_vec() }
    }

    #[test]
    fn everything_comes_out_as_it_went_in() {
        let files = [file("LiteEngine.exe", &b"program ".repeat(9000)), file("engine/one.dll", &[]), file("Licences/Größe.txt", b"text")];
        let bundle = pack(&files).unwrap();
        assert!(bundle.len() < 2000, "{}", bundle.len());
        assert_eq!(unpack(&bundle).unwrap(), files);
    }

    #[test]
    fn a_damaged_one_is_not_unpacked() {
        let bundle = pack(&[file("a.txt", &b"some text ".repeat(500))]).unwrap();
        for at in [0, 40, bundle.len() - 1] {
            let mut other = bundle.clone();
            other[at] ^= 0x55;
            assert!(unpack(&other).is_err(), "{at}");
        }
        assert!(unpack(&[]).is_err() && unpack(&bundle[..bundle.len() / 2]).is_err());
    }

    #[test]
    fn nothing_leads_out_of_the_folder() {
        for name in ["../a.txt", "C:/a.txt", "/a.txt", "a/../../b", "a.txt:hidden", ""] {
            assert!(unpack(&pack(&[file(name, b"x")]).unwrap()).is_err(), "{name}");
        }
    }
}
