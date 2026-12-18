# Data encryption

Cadmus encrypts sensitive data it stores on your Kobo.

## What is encrypted

Cadmus encrypts sensitive data before writing it to its database. For example,
when you sign in to GitHub to download a main branch or PR build, Cadmus keeps
that sign-in encrypted. See [OTA updates](./ota.md#authentication) for when the
sign-in is needed.

## Where the key lives

The key that unlocks the encrypted data stays on your Kobo, in a root-only file
under `/etc/cadmus` on the system partition. It is not on the storage you see
over USB.

This means sensitive data stored in your database cannot be read from a
computer, unless someone also extracts the key from your Kobo.

## Limits

Anyone with root access on your Kobo can read the key, so this protects copies
of your data. It does not protect a Kobo that is in someone else's hands.
