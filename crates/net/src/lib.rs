//! Gets something from the internet. Only over https, and never more than was agreed to.

use std::ffi::c_void;
use std::sync::OnceLock;
use windows::core::{w, Error, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_ABORT, E_INVALIDARG, E_OUTOFMEMORY};
use windows::Win32::Networking::WinHttp::*;

const AGENT: &str = concat!("LiteEngine/", env!("CARGO_PKG_VERSION"));
/// For finding the server, connecting, sending and every single answer.
const PATIENCE: i32 = 10_000;

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self> {
        if handle.is_null() { Err(Error::from_thread()) } else { Ok(Self(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// One for the whole program, so that connections to the same server are used again.
fn session() -> Result<*mut c_void> {
    static SESSION: OnceLock<usize> = OnceLock::new();
    let made = SESSION.get_or_init(|| unsafe {
        let session = WinHttpOpen(&HSTRING::from(AGENT), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0);
        if !session.is_null() {
            let _ = WinHttpSetTimeouts(session, PATIENCE, PATIENCE, PATIENCE, PATIENCE);
            // With it an answer can be left in the middle without losing the connection.
            let _ = WinHttpSetOption(Some(session), WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL, Some(&WINHTTP_PROTOCOL_FLAG_HTTP2.to_ne_bytes()));
        }
        session as usize
    });
    if *made == 0 { Err(Error::from_thread()) } else { Ok(*made as *mut c_void) }
}

/// Server, port, and what is asked of it.
fn parts(address: &str) -> Result<(HSTRING, u16, HSTRING)> {
    let wide: Vec<u16> = address.encode_utf16().collect();
    let mut parts = URL_COMPONENTS {
        dwStructSize: size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        ..Default::default()
    };
    unsafe {
        WinHttpCrackUrl(&wide, 0, &mut parts)?;
        if parts.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(Error::new(E_INVALIDARG, "Only https is allowed."));
        }
        let text = |start: PWSTR, length: u32| {
            if start.is_null() { &[][..] } else { std::slice::from_raw_parts(start.0, length as usize) }
        };
        let host = HSTRING::from_wide(text(parts.lpszHostName, parts.dwHostNameLength));
        let path = [text(parts.lpszUrlPath, parts.dwUrlPathLength), text(parts.lpszExtraInfo, parts.dwExtraInfoLength)].concat();
        Ok((host, parts.nPort, HSTRING::from_wide(&path)))
    }
}

/// Reads the answer in pieces. `each` gets every piece and how much there is in all, if that is
/// known, and says whether to go on.
pub fn read(address: &str, mut each: impl FnMut(&[u8], Option<u64>) -> bool) -> Result<()> {
    let (host, port, path) = parts(address)?;
    unsafe {
        let server = Handle::new(WinHttpConnect(session()?, &host, port, 0))?;
        let request = WinHttpOpenRequest(server.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
        // It has to be closed before the connection, and that is the order here.
        let request = Handle::new(request)?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let number = |what: u32| {
            let (mut value, mut size) = (0u32, size_of::<u32>() as u32);
            let asked = WinHttpQueryHeaders(request.0, what | WINHTTP_QUERY_FLAG_NUMBER, None, Some((&raw mut value).cast()), &mut size, std::ptr::null_mut());
            asked.ok().map(|()| value)
        };
        let status = number(WINHTTP_QUERY_STATUS_CODE).unwrap_or(0);
        if status != 200 {
            return Err(Error::new(E_INVALIDARG, format!("The server answered with {status}.")));
        }
        let all = number(WINHTTP_QUERY_CONTENT_LENGTH).map(u64::from);
        let mut piece = vec![0u8; 64 * 1024];
        loop {
            let mut got = 0;
            WinHttpReadData(request.0, piece.as_mut_ptr().cast(), piece.len() as u32, &mut got)?;
            if got == 0 {
                return Ok(());
            }
            if !each(&piece[..got as usize], all) {
                return Err(E_ABORT.into());
            }
        }
    }
}

/// The whole answer, if it is not longer than `most`.
pub fn get(address: &str, most: usize) -> Result<Vec<u8>> {
    let mut all = Vec::new();
    read(address, |piece, _| {
        let fits = all.len() + piece.len() <= most;
        if fits {
            all.extend_from_slice(piece);
        }
        fits
    })
    .map_err(|error| if error.code() == E_ABORT { E_OUTOFMEMORY.into() } else { error })?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_taken_apart() {
        let (host, port, path) = parts("https://example.org/a/b?c=1&d=2").unwrap();
        assert_eq!((host.to_string_lossy().as_str(), port, path.to_string_lossy().as_str()), ("example.org", 443, "/a/b?c=1&d=2"));
        assert_eq!(parts("https://example.org:8443/").unwrap().1, 8443);
        assert!(parts("http://example.org/").is_err());
        assert!(parts("file:///C:/secret.txt").is_err());
        assert!(parts("nothing").is_err());
    }
}
