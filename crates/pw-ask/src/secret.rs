//! Keeps the login information in a file, encrypted by Windows (DPAPI). Only the same user on the same PC can
//! read it. Also makes letters that cannot be predicted.

use std::io;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// 32 unpredictable bytes, in letters that can be used in a URL (43 letters).
pub(crate) fn random() -> io::Result<String> {
    Ok(URL_SAFE_NO_PAD.encode(random_bytes::<32>()?))
}

#[cfg(windows)]
pub(crate) fn random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let mut b = [0u8; N];
    // SAFETY: only writes into a live array
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(io::Error::other)?;
    Ok(b)
}

#[cfg(not(windows))]
pub(crate) fn random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    use std::io::Read as _;
    let mut b = [0u8; N];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b)
}

/// Encrypts and writes. If it ends partway, the contents before it remain.
pub(crate) fn save(path: &Path, plain: &[u8]) -> io::Result<()> {
    let sealed = seal(plain)?;
    let new = path.with_extension("new");
    std::fs::write(&new, sealed)?;
    std::fs::rename(&new, path)
}

/// Reads. `None` if there is no file.
pub(crate) fn load(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(b) => unseal(&b).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(windows)]
fn seal(plain: &[u8]) -> io::Result<Vec<u8>> {
    use windows::Win32::Security::Cryptography::{CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData};
    // SAFETY: as the blob requires, the input lives during the call
    blob(plain, |i, o| unsafe { CryptProtectData(i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, o) })
}

#[cfg(windows)]
fn unseal(sealed: &[u8]) -> io::Result<Vec<u8>> {
    use windows::Win32::Security::Cryptography::{CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData};
    // SAFETY: the same as seal
    blob(sealed, |i, o| unsafe { CryptUnprotectData(i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, o) })
}

#[cfg(windows)]
fn blob(
    data: &[u8],
    call: impl FnOnce(
        *const windows::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB,
        *mut windows::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB,
    ) -> windows::core::Result<()>,
) -> io::Result<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB;
    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len()).map_err(io::Error::other)?, pbData: data.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    call(&input, &mut output).map_err(io::Error::other)?;
    // SAFETY: it succeeded, so output points to cbData bytes allocated with LocalAlloc. They are freed once,
    // after copying
    unsafe {
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        std::ptr::write_bytes(output.pbData, 0, output.cbData as usize);
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(out)
    }
}

/// On systems other than Windows, nothing is kept until a safe place is decided.
#[cfg(not(windows))]
fn seal(_: &[u8]) -> io::Result<Vec<u8>> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(not(windows))]
fn unseal(_: &[u8]) -> io::Result<Vec<u8>> {
    Err(io::ErrorKind::Unsupported.into())
}
