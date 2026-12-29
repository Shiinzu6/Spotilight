//! Référence CoreFoundation possédée, libérée à la destruction.
use std::ffi::{c_char, c_void};
pub type Ref = *const c_void;
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(v: Ref);
    fn CFRetain(v: Ref) -> Ref;
    fn CFStringCreateWithCharacters(alloc: Ref, chars: *const u16, n: isize) -> Ref;
    fn CFStringGetLength(s: Ref) -> isize;
    fn CFStringGetCString(s: Ref, out: *mut c_char, n: isize, encoding: u32) -> u8;
    fn CFDataCreate(alloc: Ref, bytes: *const u8, n: isize) -> Ref;
    fn CFDictionaryCreate(
        alloc: Ref,
        keys: *const Ref,
        values: *const Ref,
        n: isize,
        k: *const c_void,
        v: *const c_void,
    ) -> Ref;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}
pub struct Cf(Ref);
impl Cf {
    /// Prend possession d'une référence déjà retenue.
    pub fn own(v: Ref) -> Option<Self> {
        // Pas `then_some` : il construirait la valeur, puis libérerait une référence nulle.
        (!v.is_null()).then(|| Self(v))
    }
    pub unsafe fn retain(v: Ref) -> Option<Self> {
        (!v.is_null()).then(|| Self(CFRetain(v)))
    }
    pub fn get(&self) -> Ref {
        self.0
    }
    pub fn utf16(s: &[u16]) -> Option<Self> {
        Self::own(unsafe {
            CFStringCreateWithCharacters(std::ptr::null(), s.as_ptr(), s.len() as isize)
        })
    }
    pub fn string(s: &str) -> Option<Self> {
        Self::utf16(&s.encode_utf16().collect::<Vec<_>>())
    }
    pub fn data(b: &[u8]) -> Option<Self> {
        Self::own(unsafe { CFDataCreate(std::ptr::null(), b.as_ptr(), b.len() as isize) })
    }
    pub fn dictionary(pairs: &[(Ref, Ref)]) -> Option<Self> {
        let (keys, values): (Vec<_>, Vec<_>) = pairs.iter().copied().unzip();
        Self::own(unsafe {
            CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                pairs.len() as isize,
                &raw const kCFTypeDictionaryKeyCallBacks,
                &raw const kCFTypeDictionaryValueCallBacks,
            )
        })
    }
    /// Texte d'une CFString.
    pub fn text(&self) -> Option<String> {
        const UTF8: u32 = 0x0800_0100;
        unsafe {
            let mut out = vec![0u8; CFStringGetLength(self.0) as usize * 4 + 1];
            if CFStringGetCString(self.0, out.as_mut_ptr().cast(), out.len() as isize, UTF8) == 0 {
                return None;
            }
            out.truncate(out.iter().position(|&b| b == 0)?);
            String::from_utf8(out).ok()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn null_reference_is_refused_without_release() {
        assert!(Cf::own(std::ptr::null()).is_none());
        assert!(unsafe { Cf::retain(std::ptr::null()) }.is_none());
    }
}
impl Clone for Cf {
    fn clone(&self) -> Self {
        Self(unsafe { CFRetain(self.0) })
    }
}
impl Drop for Cf {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}
