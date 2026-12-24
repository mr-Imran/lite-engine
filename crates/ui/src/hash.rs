//! SHA-256, by Windows.

use windows::core::Result;
use windows::Win32::Security::Cryptography::*;

pub struct Hash(BCRYPT_HASH_HANDLE);

impl Hash {
    pub fn new() -> Result<Self> {
        let mut handle = BCRYPT_HASH_HANDLE::default();
        unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut handle, None, None, 0) }.ok()?;
        Ok(Self(handle))
    }

    pub fn add(&mut self, piece: &[u8]) -> Result<()> {
        unsafe { BCryptHashData(self.0, piece, 0) }.ok()
    }

    pub fn end(self) -> Result<[u8; 32]> {
        let mut sum = [0; 32];
        unsafe { BCryptFinishHash(self.0, &mut sum, 0) }.ok()?;
        Ok(sum)
    }
}

impl Drop for Hash {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyHash(self.0) };
    }
}

pub fn of(data: &[u8]) -> Result<[u8; 32]> {
    let mut hash = Hash::new()?;
    hash.add(data)?;
    hash.end()
}

pub fn hex(sum: &[u8]) -> String {
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_usual_one() {
        assert_eq!(hex(&of(b"abc").unwrap()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
