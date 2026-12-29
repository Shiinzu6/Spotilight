//! Session protégée par DPAPI dans le profil Windows.
use crate::account::{Result, TOKEN};
use crate::langue::tr;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

/// Le fichier chiffré suffit : rien d'autre à effacer.
pub fn forget() {}
pub fn protect(bytes: &[u8], save: bool) -> Result<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr() as *mut _,
        };
        let mut out = CRYPT_INTEGER_BLOB::default();
        let ok = if save {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(tr(TOKEN).into());
        }
        let data = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(data)
    }
}
