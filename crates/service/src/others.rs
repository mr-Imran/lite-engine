//! Whether other programs can be heard.

use windows::core::{Interface, Result};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Threading::GetCurrentProcessId;

/// Quieter than this nobody hears it.
const SILENCE: f32 = 0.002;

/// Looks at what every other program sends to the speakers at this moment. `ours` tells which
/// processes belong to us.
pub(crate) fn can_be_heard(ours: impl Fn(u32) -> bool) -> bool {
    look(ours).unwrap_or(false)
}

fn look(ours: impl Fn(u32) -> bool) -> Result<bool> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        // Asked for every time: speakers come and go.
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        for index in 0..sessions.GetCount()? {
            let session: IAudioSessionControl2 = sessions.GetSession(index)?.cast()?;
            let own = session.GetProcessId().is_ok_and(|process| process == GetCurrentProcessId() || ours(process));
            if own || session.GetState()? != AudioSessionStateActive {
                continue;
            }
            if session.cast::<IAudioMeterInformation>()?.GetPeakValue()? > SILENCE {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
