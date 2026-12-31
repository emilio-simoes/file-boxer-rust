use aes_gcm::{Aes256Gcm, aead::AeadInOut, aead::KeyInit};
use chacha20poly1305::ChaCha20Poly1305;
use hkdf::Hkdf;
use sha2::{Sha256, Sha512};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use super::{checksum, header};
use crate::{Encryption, Error, Result};

pub(crate) const KEY_SIZE: usize = 32;
pub(crate) const SALT_SIZE: usize = 32;
const NONCE_SIZE: usize = 12;
const TAG_SIZE: usize = 16;

pub(crate) const DEFAULT_ITERATIONS: u32 = 600_000;
pub(crate) const MINIMUM_ITERATIONS: u32 = 210_000;
/// A malicious disk could otherwise take hours to open.
pub(crate) const MAXIMUM_ITERATIONS: u32 = 20_000_000;

pub(crate) type Key = Zeroizing<[u8; KEY_SIZE]>;
pub(crate) type Salt = [u8; SALT_SIZE];

pub(crate) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|error| Error::from(std::io::Error::other(error)))?;
    Ok(bytes)
}

/// Protects the blocks of one blob. Without encryption, it only notices accidents.
pub(crate) enum Protector {
    Checksum,
    Aes(Box<Aes256Gcm>),
    ChaCha(Box<ChaCha20Poly1305>),
}

impl Protector {
    /// Creates the protector of the blob with a salt. The salt must never be used for other contents.
    pub fn new(encryption: Encryption, master_key: Option<&Key>, salt: &Salt) -> Result<Self> {
        if encryption == Encryption::None {
            return Ok(Self::Checksum);
        }

        let master_key = master_key.ok_or_else(missing_key)?;
        let mut key = Key::default();
        Hkdf::<Sha256>::new(Some(salt), &master_key[..])
            .expand(b"FileBoxer blob v1", &mut key[..])
            .expect("the length of the key is valid");
        Ok(if encryption == Encryption::Aes256Gcm {
            Self::Aes(Box::new(Aes256Gcm::new((&*key).into())))
        } else {
            Self::ChaCha(Box::new(ChaCha20Poly1305::new((&*key).into())))
        })
    }

    pub fn tag_size(&self) -> usize {
        match self {
            Self::Checksum => 4,
            _ => TAG_SIZE,
        }
    }

    /// Encrypts a payload in place and writes its tag.
    pub fn protect(&self, index: u64, block_header: &[u8], payload: &mut [u8], tag: &mut [u8]) -> Result<()> {
        let nonce = nonce(index);
        match self {
            Self::Checksum => {
                tag.copy_from_slice(&checksum(&[&index.to_be_bytes(), block_header, payload]).to_be_bytes());
                return Ok(());
            }
            Self::Aes(cipher) => cipher
                .encrypt_inout_detached((&nonce).into(), block_header, payload.into())
                .map(|value| tag.copy_from_slice(&value)),
            Self::ChaCha(cipher) => cipher
                .encrypt_inout_detached((&nonce).into(), block_header, payload.into())
                .map(|value| tag.copy_from_slice(&value)),
        }
        .map_err(|_| Error::InvalidOperation("The contents could not be encrypted.".into()))
    }

    /// Checks a payload and decrypts it in place. Returns whether it is what was written.
    #[must_use]
    pub fn unprotect(&self, index: u64, block_header: &[u8], payload: &mut [u8], tag: &[u8]) -> bool {
        let nonce = nonce(index);
        match self {
            Self::Checksum => tag == checksum(&[&index.to_be_bytes(), block_header, payload]).to_be_bytes(),
            Self::Aes(cipher) => tag.try_into().is_ok_and(|tag| {
                cipher.decrypt_inout_detached((&nonce).into(), block_header, payload.into(), tag).is_ok()
            }),
            Self::ChaCha(cipher) => tag.try_into().is_ok_and(|tag| {
                cipher.decrypt_inout_detached((&nonce).into(), block_header, payload.into(), tag).is_ok()
            }),
        }
    }
}

fn nonce(index: u64) -> [u8; NONCE_SIZE] {
    let mut nonce = [0; NONCE_SIZE];
    nonce[4..].copy_from_slice(&index.to_be_bytes());
    nonce
}

pub(crate) fn missing_key() -> Error {
    Error::Corrupted("The key information of the virtual disk is missing.".into())
}

/// The master key of a disk, encrypted with the password.
#[derive(Clone, Debug)]
pub(crate) struct KeySlot {
    pub iterations: u32,
    pub salt: Salt,
    pub nonce: [u8; NONCE_SIZE],
    pub wrapped_key: [u8; KEY_SIZE],
    pub tag: [u8; TAG_SIZE],
}

impl KeySlot {
    pub fn new(master_key: &Key, password: &str, iterations: u32, disk_header: &[u8; header::SIZE]) -> Result<Self> {
        let salt = random()?;
        let nonce = random()?;
        let cipher = Aes256Gcm::new((&*derive_key(password, &salt, iterations)).into());
        // It is encrypted in place, so there is never a copy of the key to erase.
        let mut wrapped_key = **master_key;
        let tag = cipher
            .encrypt_inout_detached((&nonce).into(), disk_header, wrapped_key.as_mut_slice().into())
            .map_err(|_| Error::InvalidOperation("The key could not be encrypted.".into()))?;
        Ok(Self { iterations, salt, nonce, wrapped_key, tag: tag.into() })
    }

    pub fn unwrap(&self, password: Option<&str>, disk_header: &[u8; header::SIZE]) -> Result<Key> {
        let password = password.filter(|password| !password.is_empty()).ok_or_else(|| Error::InvalidPassword {
            missing: true,
            message: "The virtual disk is encrypted and needs a password.".into(),
        })?;
        if !(1..=MAXIMUM_ITERATIONS).contains(&self.iterations) {
            return Err(Error::Corrupted("The key information of the virtual disk is damaged.".into()));
        }

        let cipher = Aes256Gcm::new((&*derive_key(password, &self.salt, self.iterations)).into());
        let mut master_key = Zeroizing::new(self.wrapped_key);
        cipher
            .decrypt_inout_detached(
                (&self.nonce).into(),
                disk_header,
                master_key.as_mut_slice().into(),
                (&self.tag).into(),
            )
            .map_err(|_| Error::InvalidPassword { missing: false, message: "The password is incorrect.".into() })?;
        Ok(master_key)
    }
}

fn derive_key(password: &str, salt: &Salt, iterations: u32) -> Key {
    // Some systems write an accented letter as one character, and others as two.
    let password: Zeroizing<String> = Zeroizing::new(password.nfc().collect());
    let mut key = Key::default();
    pbkdf2::pbkdf2_hmac::<Sha512>(password.as_bytes(), salt, iterations, &mut key[..]);
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes<const N: usize>(text: &str) -> [u8; N] {
        std::array::from_fn(|index| u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).unwrap())
    }

    /// The values are the ones of docs/disk-format.md.
    #[test]
    fn keys_are_derived_as_the_format_says() {
        let disk_header = bytes(concat!(
            "42cd000146696c6520426f7865722046696c65000000019b7ca98c8878636016",
            "c97f4cc7ae648e746c8aa21300000200010100000000000000000000160e6b31"
        ));
        let slot = KeySlot {
            iterations: 600_000,
            salt: bytes("0ec8c779d68824018ac278c7efe28744c0ac6bfbec75b665a4be82383997b718"),
            nonce: bytes("be87fb7d38a8a4b6eb743b5f"),
            wrapped_key: bytes("80ab140f323458953608ed9dd0d3d55bc0f3e0be5497ad299fe8d933c1def7fa"),
            tag: bytes("8ee40faa07a10948cf7c7671f24a76b7"),
        };
        let password_key = derive_key("correct horse", &slot.salt, slot.iterations);
        assert_eq!(*password_key, bytes("1a16fc34e8438ee8ceea6a943e3cd87f236130e0fe18ad7bf6f92a96b1d790e1"));

        let master_key = slot.unwrap(Some("correct horse"), &disk_header).unwrap();
        assert_eq!(*master_key, bytes("9b4bd323eff774b93abdc719b0740e4caecbd7f0457ce2ffcad56806651701eb"));

        let salt = bytes("435df190fa5624555354b0bf9a23c86bff86df8e0d19d228fd4b4f51c119e406");
        let protector = Protector::new(Encryption::Aes256Gcm, Some(&master_key), &salt).unwrap();
        let mut payload: [u8; 17] = bytes("f532e28a51e935693798a3bd731af30549");
        let tag: [u8; 16] = bytes("50626e23cec7ce2ea8d174491df54980");
        assert!(protector.unprotect(0, &[0x40, 0, 0, 0x11], &mut payload, &tag));
        assert_eq!(&payload, b"Hello, FileBoxer!");
    }

    #[test]
    fn checksums_have_no_final_inversion() {
        assert_eq!(checksum(&[b"123456789"]), 0x1CF9_6D7C);
        assert_eq!(checksum(&[b"1234", b"56789"]), 0x1CF9_6D7C);
    }
}
