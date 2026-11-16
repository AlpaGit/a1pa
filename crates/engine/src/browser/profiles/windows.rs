//! DPAPI unwraps only the legacy per-user key. No elevation, service, injection or system edit.

use std::ffi::c_void;
use std::path::Path;

use base64::Engine as _;

#[repr(C)]
struct Blob {
    length: u32,
    bytes: *mut u8,
}

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptUnprotectData(
        input: *const Blob,
        description: *mut *mut u16,
        entropy: *const Blob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

pub(super) fn key(root: &Path) -> Option<ring::aead::LessSafeKey> {
    // Read only after explicit import. Local State is never copied or written in a1pa's data.
    let state = std::fs::read(root.join("Local State")).ok()?;
    let state: serde_json::Value = serde_json::from_slice(&state).ok()?;
    let encoded = state.pointer("/os_crypt/encrypted_key")?.as_str()?;
    // DPAPI owns the wrapping format; base64 decoding is the only intermediate key buffer.
    let wrapped = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let wrapped = wrapped.strip_prefix(b"DPAPI")?;
    let key = unprotect(wrapped)?;
    let key = ring::aead::UnboundKey::new(&ring::aead::AES_256_GCM, &key).ok()?;
    Some(ring::aead::LessSafeKey::new(key))
}

pub(super) fn unprotect(value: &[u8]) -> Option<Vec<u8>> {
    let input = Blob {
        length: u32::try_from(value.len()).ok()?,
        bytes: value.as_ptr().cast_mut(),
    };
    let mut output = Blob {
        length: 0,
        bytes: std::ptr::null_mut(),
    };
    // SAFETY: both blobs are initialized and live across the call, input covers its stated
    // length, optional parameters are null. UI_FORBIDDEN prevents DPAPI from opening a prompt.
    if unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            1,
            &mut output,
        )
    } == 0
    {
        return None;
    }
    if output.bytes.is_null() {
        return None;
    }
    // SAFETY: a successful DPAPI call returned exactly length initialized bytes in LocalAlloc
    // memory. Copying them before LocalFree transfers their lifetime to this short-lived buffer.
    let plain =
        unsafe { std::slice::from_raw_parts(output.bytes, output.length as usize) }.to_vec();
    // SAFETY: DPAPI documents ownership of this pointer via LocalFree, called once after copying.
    unsafe {
        LocalFree(output.bytes.cast());
    }
    Some(plain)
}
