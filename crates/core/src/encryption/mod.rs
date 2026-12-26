//! Device-bound authenticated encryption for values stored at rest.

mod key_file;

use std::{path::PathBuf, sync::Arc};

use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, Generate, KeyInit, Payload},
};
use hkdf::Hkdf;
use secrecy::{ExposeSecret, SecretBox, zeroize::Zeroizing};
use sha2::Sha256;

const KEY_LEN: usize = 32;
const KEY_DERIVATION_SALT: &[u8] = b"cadmus/device-key-salt/v1";
const INSECURE_DEVELOPMENT_KEY: [u8; KEY_LEN] = *b"cadmus-insecure-development-key!";
const BLOB_VERSION: u8 = 1;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
const MIN_BLOB_LEN: usize = 1 + NONCE_LEN + TAG_LEN;

/// What a protected value is used for.
///
/// Each purpose derives its own subkey and binds the ciphertext to its label as
/// associated data, so values cannot be replayed under another purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The kept GitHub sign-in.
    GithubToken,
    /// The reader.dict purchase license token.
    ReaderDictLicense,
}

impl Purpose {
    /// Returns the stable purpose label used for key derivation and AAD.
    pub const fn label(self) -> &'static str {
        match self {
            Self::GithubToken => "cadmus/github-token/v1",
            Self::ReaderDictLicense => "cadmus/reader-dict-license/v1",
        }
    }
}

/// Where the device encryption key comes from.
#[derive(Debug, Clone)]
pub enum KeySource {
    /// Load or create a 32-byte key file at this path.
    File(PathBuf),
    /// Use the fixed, public development key.
    Development,
}

/// Failure to encrypt or decrypt a protected value.
#[derive(Debug, thiserror::Error)]
pub enum EncryptionError {
    /// No device key is available for this run.
    #[error("device key unavailable")]
    Unavailable,
    /// The blob is damaged, has an unknown version, or was encrypted with a
    /// different key or purpose.
    #[error("decryption failed")]
    Decrypt,
}

/// Authenticated encryption with a key bound to the device.
///
/// Cloning shares the key; hold one instance and pass clones where needed.
#[derive(Clone)]
pub struct Encryption {
    key: Option<Arc<SecretBox<[u8; KEY_LEN]>>>,
}

impl Encryption {
    /// Loads or creates the key per `source`.
    ///
    /// Never fails: on an I/O or permission error it logs a warning and returns
    /// an unavailable instance, so callers never fall back to plain text.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn from_source(source: &KeySource) -> Self {
        match source {
            KeySource::File(path) => match key_file::load_or_create(path).await {
                Ok(key) => Self::with_key(key),
                Err(error) => {
                    tracing::warn!(
                        path = %path.display(),
                        error = %error,
                        "device key unavailable; encryption disabled"
                    );
                    Self::unavailable()
                }
            },
            KeySource::Development => {
                tracing::info!("using the insecure development encryption key");
                Self::development()
            }
        }
    }

    /// Returns an instance using the fixed, compiled-in development key.
    ///
    /// INSECURE: the development key is public and provides no protection. It is
    /// only for emulator, deviceless, and test builds.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub fn development() -> Self {
        Self::with_key(SecretBox::new(Box::new(INSECURE_DEVELOPMENT_KEY)))
    }

    /// Returns an instance with no key.
    ///
    /// Every [`Self::encrypt`] and [`Self::decrypt`] call returns
    /// [`EncryptionError::Unavailable`].
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub fn unavailable() -> Self {
        Self { key: None }
    }

    /// Encrypts `secret` for `purpose`.
    ///
    /// The secret is exposed only for the duration of the encryption. The blob
    /// is `0x01 || nonce(24) || ciphertext || tag(16)` with a fresh random
    /// nonce.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub fn encrypt<S>(
        &self,
        purpose: Purpose,
        secret: &impl ExposeSecret<S>,
    ) -> Result<Vec<u8>, EncryptionError>
    where
        S: AsRef<[u8]> + ?Sized,
    {
        self.encrypt_labeled(purpose.label(), secret.expose_secret().as_ref())
    }

    /// Decrypts `blob` for `purpose`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub fn decrypt(
        &self,
        purpose: Purpose,
        blob: &[u8],
    ) -> Result<SecretBox<[u8]>, EncryptionError> {
        self.decrypt_labeled(purpose.label(), blob)
    }

    /// Test helper: builds an instance with an arbitrary key, to simulate
    /// another device.
    #[cfg(test)]
    pub(crate) fn from_key_bytes(key: [u8; KEY_LEN]) -> Self {
        Self::with_key(SecretBox::new(Box::new(key)))
    }

    fn with_key(key: SecretBox<[u8; KEY_LEN]>) -> Self {
        Self {
            key: Some(Arc::new(key)),
        }
    }

    fn encrypt_labeled(&self, label: &str, plaintext: &[u8]) -> Result<Vec<u8>, EncryptionError> {
        let cipher = self.cipher(label)?;
        let nonce = XNonce::try_generate().map_err(|_| EncryptionError::Unavailable)?;
        let ciphertext = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad: label.as_bytes(),
                },
            )
            .map_err(|_| EncryptionError::Decrypt)?;
        let mut blob = Vec::with_capacity(1 + NONCE_LEN + ciphertext.len());
        blob.push(BLOB_VERSION);
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ciphertext);
        Ok(blob)
    }

    fn decrypt_labeled(
        &self,
        label: &str,
        blob: &[u8],
    ) -> Result<SecretBox<[u8]>, EncryptionError> {
        let cipher = self.cipher(label)?;
        let (&version, rest) = blob.split_first().ok_or(EncryptionError::Decrypt)?;
        if version != BLOB_VERSION || blob.len() < MIN_BLOB_LEN {
            return Err(EncryptionError::Decrypt);
        }
        let (nonce_bytes, ciphertext) = rest
            .split_at_checked(NONCE_LEN)
            .ok_or(EncryptionError::Decrypt)?;
        let nonce = XNonce::try_from(nonce_bytes).map_err(|_| EncryptionError::Decrypt)?;
        let ciphertext_len = ciphertext.len();
        if ciphertext_len < TAG_LEN {
            return Err(EncryptionError::Decrypt);
        }
        let plaintext = cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: ciphertext,
                    aad: label.as_bytes(),
                },
            )
            .map_err(|_| EncryptionError::Decrypt)?;
        Ok(SecretBox::<[u8]>::from(plaintext))
    }

    fn cipher(&self, label: &str) -> Result<XChaCha20Poly1305, EncryptionError> {
        let key = self.key.as_ref().ok_or(EncryptionError::Unavailable)?;
        let mut subkey = Zeroizing::new([0u8; KEY_LEN]);
        Hkdf::<Sha256>::new(Some(KEY_DERIVATION_SALT), &key.expose_secret()[..])
            .expand(label.as_bytes(), &mut subkey[..])
            .map_err(|_| EncryptionError::Unavailable)?;
        XChaCha20Poly1305::new_from_slice(&subkey[..]).map_err(|_| EncryptionError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
    };

    use super::*;

    const PLAINTEXT: &[u8] = b"gho_test_github_sign_in_value";

    fn secret() -> SecretBox<[u8]> {
        SecretBox::from(PLAINTEXT.to_vec())
    }

    fn test_key(bytes: u8) -> Encryption {
        Encryption::from_key_bytes([bytes; KEY_LEN])
    }

    fn assert_decrypt_err(result: Result<SecretBox<[u8]>, EncryptionError>) {
        assert!(matches!(result, Err(EncryptionError::Decrypt)));
    }

    fn key_path(root: &Path) -> PathBuf {
        root.join("etc").join("cadmus").join("device.key")
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn purpose_label_is_stable() {
        assert_eq!(Purpose::GithubToken.label(), "cadmus/github-token/v1");
        assert_eq!(
            Purpose::ReaderDictLicense.label(),
            "cadmus/reader-dict-license/v1"
        );
    }

    #[test]
    fn round_trip() {
        let encryption = test_key(1);
        let blob = encryption.encrypt(Purpose::GithubToken, &secret()).unwrap();
        let plaintext = encryption.decrypt(Purpose::GithubToken, &blob).unwrap();
        assert_eq!(plaintext.expose_secret(), PLAINTEXT);
    }

    #[test]
    fn different_key_fails() {
        let encryption = test_key(1);
        let other_device = test_key(2);
        let blob = encryption.encrypt(Purpose::GithubToken, &secret()).unwrap();
        assert_decrypt_err(other_device.decrypt(Purpose::GithubToken, &blob));
    }

    #[test]
    fn different_purpose_fails() {
        let encryption = test_key(3);
        let other_label = "cadmus/other-purpose/v1";
        let blob = encryption.encrypt_labeled(other_label, PLAINTEXT).unwrap();
        assert_decrypt_err(encryption.decrypt(Purpose::GithubToken, &blob));

        let blob = encryption.encrypt(Purpose::GithubToken, &secret()).unwrap();
        assert_decrypt_err(encryption.decrypt_labeled(other_label, &blob));
    }

    #[test]
    fn tampered_byte_fails() {
        let encryption = test_key(4);
        let mut blob = encryption.encrypt(Purpose::GithubToken, &secret()).unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 0x01;
        assert_decrypt_err(encryption.decrypt(Purpose::GithubToken, &blob));
    }

    #[test]
    fn unknown_version_fails() {
        let encryption = test_key(5);
        let mut blob = encryption.encrypt(Purpose::GithubToken, &secret()).unwrap();
        blob[0] = BLOB_VERSION + 1;
        assert_decrypt_err(encryption.decrypt(Purpose::GithubToken, &blob));
    }

    #[test]
    fn short_blob_fails() {
        let encryption = test_key(6);
        assert_decrypt_err(encryption.decrypt(Purpose::GithubToken, &[]));
        assert_decrypt_err(encryption.decrypt(Purpose::GithubToken, &[BLOB_VERSION]));
        let short = [BLOB_VERSION; MIN_BLOB_LEN - 1];
        assert_decrypt_err(encryption.decrypt(Purpose::GithubToken, &short));
    }

    #[test]
    fn two_encryptions_differ() {
        let encryption = test_key(7);
        let first = encryption.encrypt(Purpose::GithubToken, &secret()).unwrap();
        let second = encryption.encrypt(Purpose::GithubToken, &secret()).unwrap();
        assert_ne!(first, second);
        assert_eq!(
            encryption
                .decrypt(Purpose::GithubToken, &first)
                .unwrap()
                .expose_secret(),
            PLAINTEXT
        );
        assert_eq!(
            encryption
                .decrypt(Purpose::GithubToken, &second)
                .unwrap()
                .expose_secret(),
            PLAINTEXT
        );
    }

    #[test]
    fn unavailable_fails_both_ways() {
        let encryption = Encryption::unavailable();
        assert!(matches!(
            encryption.encrypt(Purpose::GithubToken, &secret()),
            Err(EncryptionError::Unavailable)
        ));
        assert!(matches!(
            encryption.decrypt(Purpose::GithubToken, &[BLOB_VERSION; MIN_BLOB_LEN]),
            Err(EncryptionError::Unavailable)
        ));
    }

    #[tokio::test]
    async fn development_key_is_shared_between_instances() {
        let first = Encryption::development();
        let second = Encryption::from_source(&KeySource::Development).await;
        let blob = first.encrypt(Purpose::GithubToken, &secret()).unwrap();
        assert_eq!(
            second
                .decrypt(Purpose::GithubToken, &blob)
                .unwrap()
                .expose_secret(),
            PLAINTEXT
        );
    }

    #[tokio::test]
    async fn key_file_created_with_private_modes() {
        let root = tempfile::tempdir().unwrap();
        let path = key_path(root.path());
        let encryption = Encryption::from_source(&KeySource::File(path.clone())).await;
        let blob = encryption.encrypt(Purpose::GithubToken, &secret()).unwrap();
        assert_eq!(
            encryption
                .decrypt(Purpose::GithubToken, &blob)
                .unwrap()
                .expose_secret(),
            PLAINTEXT
        );
        assert_eq!(fs::read(&path).unwrap().len(), KEY_LEN);
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        let entries = fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(entries, 1);
    }

    #[tokio::test]
    async fn key_file_reused_across_loads() {
        let root = tempfile::tempdir().unwrap();
        let path = key_path(root.path());
        let encryption = Encryption::from_source(&KeySource::File(path.clone())).await;
        let blob = encryption.encrypt(Purpose::GithubToken, &secret()).unwrap();
        let first_bytes = fs::read(&path).unwrap();

        let reloaded = Encryption::from_source(&KeySource::File(path.clone())).await;
        assert_eq!(fs::read(&path).unwrap(), first_bytes);
        assert_eq!(
            reloaded
                .decrypt(Purpose::GithubToken, &blob)
                .unwrap()
                .expose_secret(),
            PLAINTEXT
        );
    }

    #[tokio::test]
    async fn wrong_length_key_file_is_replaced() {
        let root = tempfile::tempdir().unwrap();
        let path = key_path(root.path());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"too short").unwrap();

        let encryption = Encryption::from_source(&KeySource::File(path.clone())).await;
        let key = fs::read(&path).unwrap();
        assert_eq!(key.len(), KEY_LEN);
        assert_ne!(key.as_slice(), &b"too short"[..]);
        assert_eq!(mode(&path), 0o600);

        let blob = encryption.encrypt(Purpose::GithubToken, &secret()).unwrap();
        assert_eq!(
            encryption
                .decrypt(Purpose::GithubToken, &blob)
                .unwrap()
                .expose_secret(),
            PLAINTEXT
        );
    }

    #[tokio::test]
    async fn unwritable_directory_is_unavailable() {
        let root = tempfile::tempdir().unwrap();
        let blocker = root.path().join("not-a-directory");
        fs::write(&blocker, b"regular file").unwrap();
        let path = blocker.join("device.key");

        let encryption = Encryption::from_source(&KeySource::File(path)).await;
        assert!(matches!(
            encryption.encrypt(Purpose::GithubToken, &secret()),
            Err(EncryptionError::Unavailable)
        ));
    }
}
