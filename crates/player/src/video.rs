//! Pictures of a video, one after the other.

use crate::brush::Coding;
use crate::gpu::Gpu;
use std::path::{Path, PathBuf};
use windows::core::{Interface, Result, GUID, HSTRING};
use windows::Win32::Graphics::Direct3D11::{ID3D11Texture2D, D3D11_BIND_DECODER, D3D11_BIND_SHADER_RESOURCE};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

const PICTURES: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const TICKS: f64 = 1e7;

pub(crate) struct Video {
    reader: IMFSourceReader,
    pub(crate) about: About,
    /// To open it again without the short way.
    again: Option<(PathBuf, IMFDXGIDeviceManager)>,
    last: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct About {
    pub(crate) size: (u32, u32),
    /// Quarter turns to the right.
    pub(crate) turns: u8,
    pub(crate) per_second: f64,
    pub(crate) coding: Coding,
    /// From 0 to 255, and not from 16 to 235.
    pub(crate) whole_range: bool,
}

/// A picture in the memory of the graphics chip. The decoder uses its place again afterwards.
pub(crate) struct Picture {
    pub(crate) texture: ID3D11Texture2D,
    pub(crate) layer: u32,
    /// Seconds since the beginning.
    pub(crate) at: f64,
    /// Keeps the place from being used again.
    #[allow(dead_code)]
    pub(crate) sample: Option<IMFSample>,
}

pub(crate) enum Next {
    Picture(Picture),
    /// Nothing this time, but there is more.
    Nothing,
    End,
}

/// Two numbers that Media Foundation keeps in one.
fn pair(kind: &IMFMediaType, name: &GUID) -> Option<(u32, u32)> {
    let both = unsafe { kind.GetUINT64(name) }.ok()?;
    Some(((both >> 32) as u32, both as u32))
}

impl Video {
    pub(crate) fn open(file: &Path, gpu: &Gpu) -> Result<Self> {
        let (reader, about) = Self::reader(file, &gpu.shared, true)?;
        Ok(Self { reader, about, again: Some((file.into(), gpu.shared.clone())), last: -1.0 })
    }

    /// The short way needs less memory, since the decoder gives every picture away at once. With some
    /// videos they are not in their order then.
    fn reader(file: &Path, shared: &IMFDXGIDeviceManager, short: bool) -> Result<(IMFSourceReader, About)> {
        unsafe {
            let mut how = None;
            MFCreateAttributes(&mut how, 3)?;
            let how = how.expect("attributes, as there was no error");
            how.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, shared)?;
            how.SetUINT32(&MF_LOW_LATENCY, short.into())?;
            // The pictures are drawn right out of the memory of the decoder, if it allows that.
            how.SetUINT32(&MF_SOURCE_READER_D3D11_BIND_FLAGS, (D3D11_BIND_DECODER.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file), &how)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(PICTURES, true)?;
            let wanted = MFCreateMediaType()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            reader.SetCurrentMediaType(PICTURES, None, &wanted)?;
            let about = Self::about(&reader)?;
            Ok((reader, about))
        }
    }

    fn about(reader: &IMFSourceReader) -> Result<About> {
        let kind = unsafe { reader.GetCurrentMediaType(PICTURES) }?;
        let size = pair(&kind, &MF_MT_FRAME_SIZE).unwrap_or((1, 1));
        let rate = pair(&kind, &MF_MT_FRAME_RATE).filter(|rate| rate.0 > 0 && rate.1 > 0).unwrap_or((30, 1));
        let number = |name: &GUID| unsafe { kind.GetUINT32(name) }.unwrap_or(0);
        let degrees = number(&MF_MT_VIDEO_ROTATION);
        let says = MFVideoTransferMatrix(number(&MF_MT_YUV_MATRIX) as i32);
        // Small videos that do not say it are from the time of television.
        let old = says == MFVideoTransferMatrix_Unknown && size.1 <= 576 && size.0 <= 1024;
        let coding = if old || says == MFVideoTransferMatrix_BT601 {
            Coding::Old
        } else if [MFVideoTransferMatrix_BT2020_10, MFVideoTransferMatrix_BT2020_12].contains(&says) {
            Coding::Wide
        } else {
            Coding::Usual
        };
        let whole_range = number(&MF_MT_VIDEO_NOMINAL_RANGE) == MFNominalRange_0_255.0 as u32;
        let per_second = f64::from(rate.0) / f64::from(rate.1);
        Ok(About { size, turns: (degrees / 90 % 4) as u8, per_second, coding, whole_range })
    }

    pub(crate) fn next(&mut self) -> Result<Next> {
        let (mut flags, mut time, mut sample) = (0, 0, None);
        unsafe { self.reader.ReadSample(PICTURES, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)) }?;
        let says = |flag: MF_SOURCE_READER_FLAG| flags & flag.0 as u32 != 0;
        if says(MF_SOURCE_READERF_ENDOFSTREAM) {
            return Ok(Next::End);
        }
        if says(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) {
            // This comes together with a picture.
            self.about = Self::about(&self.reader)?;
        }
        let Some(sample) = sample else {
            return Ok(Next::Nothing);
        };
        let at = time as f64 / TICKS;
        if at < self.last {
            if let Some((file, shared)) = self.again.take() {
                (self.reader, self.about) = Self::reader(&file, &shared, false)?;
                self.go(self.last)?;
                return Ok(Next::Nothing);
            }
        }
        self.last = at;
        unsafe {
            let buffer: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
            let mut texture: Option<ID3D11Texture2D> = None;
            buffer.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast())?;
            let (texture, layer) = (texture.expect("a texture, as there was no error"), buffer.GetSubresourceIndex()?);
            Ok(Next::Picture(Picture { texture, layer, at, sample: Some(sample) }))
        }
    }

    pub(crate) fn rewind(&mut self) -> Result<()> {
        self.last = -1.0;
        self.go(0.0)
    }

    #[cfg(test)]
    pub(crate) fn short(&self) -> bool {
        self.again.is_some()
    }

    fn go(&self, to: f64) -> Result<()> {
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from((to * TICKS) as i64)) }
    }
}
