<!-- i18n:skip-start -->

# Sensitive data

Sensitive data, such as credentials, tokens, and other secrets, MUST be encrypted before Cadmus
writes it to the database or any other file. Never store it in plain text, and never log it. The
database lives on storage that is copied over USB and readable by every user on the device, so
encryption is what keeps a copy of it from leaking secrets. Signatures are in the
<a href="/api/cadmus_core/encryption/index.html">`encryption` rustdoc</a>.

## How it works

- **Device key**: 32 random bytes that never leave the device. The device decides where the key
  comes from through `DevicePaths::key_source`. On Kobo it is a root-only file on the system
  partition, created on first start. The emulator, deviceless builds, and tests use a fixed,
  insecure development key.
- **Purpose**: each kind of secret is a `Purpose` variant with a stable label such as
  `cadmus/github-token/v1`. Cadmus derives a separate key per purpose (HKDF-SHA256) and binds the
  ciphertext to the label, so a value saved for one purpose never decrypts as another.
- **Blob**: `Encryption::encrypt` returns `version || nonce || ciphertext || tag`
  (XChaCha20-Poly1305 with a random nonce per write). Store it in a `BLOB` column.

## Using it

1. Add a `Purpose` variant for the new secret, with a label `cadmus/<name>/v1`. Never rename or
   reuse a label: values saved under it would no longer decrypt.
2. Store the encrypted value in a `BLOB` column.
3. Take the `Encryption` from the app context (`context.encryption`) or, in a runtime migration,
   from `MigrationContext::encryption`. Tests use
   `Encryption::development()` or `Encryption::unavailable()`.
4. Decide what your purpose does with a value it cannot decrypt. The encryption module never
   deletes anything. Delete only data that can be recreated, like a sign-in; keep anything else.

## Example

```rust
{{#include ../../../crates/core/tests/encryption_examples/secret_store.rs:3:}}
```

<!-- i18n:skip-end -->
