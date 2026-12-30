//! Current-user DPAPI. Keep the entropy stable across releases.
use windows::core::{Error, Result};
use windows::Win32::Foundation::{E_INVALIDARG, HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::*;

pub fn seal(plain: &[u8]) -> Result<Vec<u8>> {
    convert(plain, true)
}

pub fn open(sealed: &[u8]) -> Result<Vec<u8>> {
    convert(sealed, false)
}

fn blob(b: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
    let len = b.len().try_into().map_err(|_| Error::from(E_INVALIDARG))?;
    Ok(CRYPT_INTEGER_BLOB { cbData: len, pbData: b.as_ptr().cast_mut() })
}

fn convert(bytes: &[u8], protect: bool) -> Result<Vec<u8>> {
    let input = blob(bytes)?;
    let entropy = blob(b"Smooth Plus clipboard history v1")?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        // Both input blobs are read-only. Only the result belongs to LocalAlloc.
        if protect {
            CryptProtectData(&input, None, Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)?;
        } else {
            CryptUnprotectData(&input, None, Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)?;
        }
        if out.pbData.is_null() {
            return Ok(Vec::new());
        }
        let data = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = data.to_vec();
        if !protect {
            for b in data {
                std::ptr::write_volatile(b, 0);
            }
        }
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn current_user_round_trip() {
        let plain = b"clipboard history round trip";
        let sealed = super::seal(plain).unwrap();
        assert!(!sealed.windows(plain.len()).any(|w| w == plain));
        assert_eq!(super::open(&sealed).unwrap().as_slice(), plain);
        assert!(super::open(&sealed[..8]).is_err());
    }
}
