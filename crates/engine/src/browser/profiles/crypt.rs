//! Chromium's documented legacy encryption formats. App-bound values stay in their source.

use sha2::{Digest, Sha256};

use super::discover::Source;

pub(super) struct Keys {
    pub gcm: Option<ring::aead::LessSafeKey>,
    pub cbc: Option<[u8; 16]>,
    pub fallback: Option<[u8; 16]>,
    pub empty: Option<[u8; 16]>,
}

impl Keys {
    pub fn load(source: &Source) -> Self {
        #[cfg(windows)]
        {
            Self {
                gcm: super::windows::key(&source.root),
                cbc: None,
                fallback: None,
                empty: None,
            }
        }
        #[cfg(not(windows))]
        {
            let secret = unix_secret(source);
            Self {
                gcm: None,
                cbc: secret
                    .as_deref()
                    .map(|s| derive(s, if cfg!(target_os = "macos") { 1003 } else { 1 })),
                fallback: cfg!(target_os = "linux").then(|| derive(b"peanuts", 1)),
                empty: cfg!(target_os = "linux").then(|| derive(b"", 1)),
            }
        }
    }

    pub fn decrypt(&self, encrypted: &[u8], host: &str, version: u32) -> Option<String> {
        let (prefix, payload) = encrypted.split_at(encrypted.len().min(3));
        if prefix == b"v20" {
            return None;
        }
        if cfg!(windows) {
            if prefix != b"v10" {
                return None;
            }
            let key = self.gcm.as_ref()?;
            let (nonce, ciphertext) = payload.split_at_checked(12)?;
            let nonce = ring::aead::Nonce::try_assume_unique_for_key(nonce).ok()?;
            // Decryption needs a mutable buffer; the SQLite row remains borrowed and unchanged.
            let mut plain = ciphertext.to_vec();
            let decoded = key
                .open_in_place(nonce, ring::aead::Aad::empty(), &mut plain)
                .ok()?;
            domain_value(decoded, host, version)
        } else {
            let key = match prefix {
                b"v10" => self.fallback.as_ref().or(self.cbc.as_ref()),
                b"v11" => self.cbc.as_ref(),
                _ => None,
            };
            if prefix != b"v10" && prefix != b"v11" {
                return domain_value(encrypted, host, version);
            }
            let decode = |key: &[u8; 16]| domain_value(&decrypt_cbc(payload, key)?, host, version);
            decode(key?).or_else(|| self.empty.as_ref().and_then(decode))
        }
    }
}

fn domain_value(plain: &[u8], host: &str, version: u32) -> Option<String> {
    let value = if version >= 24 {
        let (hash, value) = plain.split_at_checked(32)?;
        if hash != Sha256::digest(host.as_bytes()).as_slice() {
            return None;
        }
        value
    } else {
        plain
    };
    // A valid UTF-8 value becomes an owned CDP parameter after the SQLite row is released.
    std::str::from_utf8(value).ok().map(str::to_owned)
}

fn decrypt_cbc(payload: &[u8], key: &[u8; 16]) -> Option<Vec<u8>> {
    use cbc::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
    // CBC decrypts in place; exactly one row buffer, never a persistent decrypted database.
    let mut value = payload.to_vec();
    let length = cbc::Decryptor::<aes::Aes128>::new(key.into(), (&[b' '; 16]).into())
        .decrypt_padded_mut::<Pkcs7>(&mut value)
        .ok()?
        .len();
    value.truncate(length);
    Some(value)
}

#[cfg(any(not(windows), test))]
fn derive(secret: &[u8], iterations: u32) -> [u8; 16] {
    let mut key = [0; 16];
    // INVARIANT: the two Chromium formats use the nonzero counts 1 and 1003.
    let iterations = std::num::NonZeroU32::new(iterations).expect("Chromium PBKDF2 count");
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA1,
        iterations,
        b"saltysalt",
        secret,
        &mut key,
    );
    key
}

#[cfg(not(windows))]
fn unix_secret(source: &Source) -> Option<Vec<u8>> {
    use std::io::Read as _;
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("/usr/bin/security");
        // One OS lookup per explicit import, the browser service name is fixed by discovery.
        command.args([
            "find-generic-password",
            "-w",
            "-s",
            &format!("{} Safe Storage", source.secret),
        ]);
        command
    };
    #[cfg(not(target_os = "macos"))]
    let mut command = {
        let mut command = Command::new("secret-tool");
        command.args(["lookup", "application", source.secret]);
        command
    };
    // The subprocess receives no cookie data and its diagnostic output is never logged.
    // Missing/locked OS storage only prevents its encrypted rows; plain cookies still import.
    let mut process = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let status = loop {
        match process.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            _ => {
                let _ = process.kill();
                let _ = process.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    // OS browser secrets are short. The buffer is held only while deriving this import's key.
    let mut secret = Vec::new();
    process
        .stdout
        .take()?
        .take(4096)
        .read_to_end(&mut secret)
        .ok()?;
    if secret.ends_with(b"\n") {
        secret.pop();
    }
    if secret.is_empty() {
        None
    } else {
        Some(secret)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_binding_and_utf8_are_validated() {
        let host = ".example.test";
        let mut value = Sha256::digest(host).to_vec();
        value.extend_from_slice("session-é".as_bytes());
        assert_eq!(domain_value(&value, host, 24).as_deref(), Some("session-é"));
        assert_eq!(domain_value(&value, "other.test", 24), None);
        assert_eq!(domain_value(b"\xff", host, 23), None);
    }

    #[test]
    fn cbc_uses_chromium_padding_and_key_derivation() {
        use cbc::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
        let key = derive(b"peanuts", 1);
        assert_eq!(
            key,
            [
                0xfd, 0x62, 0x1f, 0xe5, 0xa2, 0xb4, 0x02, 0x53, 0x9d, 0xfa, 0x14, 0x7c, 0xa9, 0x27,
                0x27, 0x78
            ]
        );
        let mut payload = [0; 32];
        payload[..5].copy_from_slice(b"value");
        let encrypted = cbc::Encryptor::<aes::Aes128>::new((&key).into(), (&[b' '; 16]).into())
            .encrypt_padded_mut::<Pkcs7>(&mut payload, 5)
            .unwrap();
        assert_eq!(decrypt_cbc(encrypted, &key).unwrap(), b"value");
        payload[15] ^= 1;
        assert!(decrypt_cbc(&payload[..16], &key).is_none());
    }

    #[test]
    fn gcm_checks_authentication_and_app_bound_values_remain_unread() {
        let key = ring::aead::UnboundKey::new(&ring::aead::AES_256_GCM, &[7; 32]).unwrap();
        let key = ring::aead::LessSafeKey::new(key);
        let nonce = [9; 12];
        let mut encrypted = b"value".to_vec();
        key.seal_in_place_append_tag(
            ring::aead::Nonce::assume_unique_for_key(nonce),
            ring::aead::Aad::empty(),
            &mut encrypted,
        )
        .unwrap();
        let mut value = b"v10".to_vec();
        value.extend_from_slice(&nonce);
        value.extend_from_slice(&encrypted);
        let keys = Keys {
            gcm: Some(key),
            cbc: None,
            fallback: None,
            empty: None,
        };
        if cfg!(windows) {
            assert_eq!(
                keys.decrypt(&value, "example.test", 23).as_deref(),
                Some("value")
            );
            *value.last_mut().unwrap() ^= 1;
            assert_eq!(keys.decrypt(&value, "example.test", 23), None);
            assert_eq!(keys.decrypt(b"v10short", "example.test", 23), None);
        }
        assert_eq!(keys.decrypt(b"v20app-bound", "example.test", 24), None);
    }
}
