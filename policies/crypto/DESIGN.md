# `rudder_crypto` — design notes

Keys and certificates of the agent: reading, creating and repairing them. For the agent
(`policies/`) and the relay (`relay/sources/`), so that both go through one
implementation: two implementations of the same check can disagree, and any disagreement
can be used to bypass authentication.

**Only `rudder agent crypto` uses this crate** (`policies/agent`), on Linux. `setup` calls
`identity::ensure`, `info` displays what the files contain. Everything else, `rudder agent
check` included, still uses shell and PowerShell scripts calling `openssl` and `cf-key`.

## Modules

| Module | Content |
|---|---|
| `identity` | `ensure`: makes the private key, public key and certificate files right |
| `key` | `PublicKeyHash`, the `sha256//<base64>` SPKI hash used for pinning |
| `key::rsa` | RSA key files, key creation, removal of the legacy passphrases, CFEngine key digest |
| `certificate` | Reads the node id and key hash of a certificate, creates the agent certificate |

The crate knows no standard path: the caller passes them (`Paths` in `policies/agent`). The
cryptography is OpenSSL's, through the `openssl` crate, as in relayd.

## Repairing the identity (`identity::ensure`)

Does what `check_and_fix_keys` does in `rudder-agent/share/commands/agent-check`. The
private key is the node's identity, so the rules differ between it and the files derived
from it:

| | Missing | Others could have modified it, unreadable, encrypted, too small, not the right content | Made for another key or node | Others can read it | Otherwise |
|---|---|---|---|---|---|
| Private key | Created | **Error**, file untouched, nothing derived | | Kept, permissions fixed | Kept |
| Public key | Created | Replaced | Replaced | Kept | Kept |
| Certificate | Created | Replaced | Replaced | Kept | Kept |

- **An existing private key is never regenerated.** A new key silently changes the node's
  identity, which the server only accepts again through a reset or the node update API. A
  human decides. This includes an empty file, which `agent-check` treats as missing.
- **A file holding a private key is never replaced**, even at the public key or
  certificate path: it may be the only copy of another key pair.
- **Files are matched by `PublicKeyHash`**, so a public key in another format for the right
  key is kept. Certificates are not renewed on expiry: under pinning, expiry is not a
  control. `CertificateInfo` has the validity dates for display only.
- **Left to the caller:** backups (`agent-check` keeps the old certificate, and restores
  missing files from backups), and sending an inventory after `PrivateKeyOutcome::Created`.

## Keys

- **Created keys are RSA 4096**, as with `cf-key -T 4096`. Files are PKCS#1, unencrypted
  for the private key, as `localhost.priv` and `localhost.pub` are on Linux.
- **Keys below 2048 bits are refused** everywhere, public or private, and in certificates.
  2048 is the size of agents installed before 4.3. `RsaKeySize` cannot hold a smaller
  value. This is stricter than today's agents, which accept any size.
- **Encrypted private keys are refused**, except by `remove_legacy_passphrase`, which the
  caller runs before anything else, `identity::ensure` included. It rewrites unencrypted a
  key using one of the legacy passphrases (`"Cfengine passphrase"`, and
  `"Rudder-dsc passphrase"` on Windows): they are the same on every installation, so they
  protect nothing. OpenSSL is never left to prompt for their passphrase on the terminal.
- **`CfengineKeyDigest` is MD5**, for interoperating with CFEngine only
  (`ppkeys/root-MD5=<hex>.pub`). It names a key and does not authenticate it: compare keys
  by `PublicKeyHash`. It is `None` when OpenSSL refuses MD5 (FIPS). A test pins the same
  values as the webapp's `CertificateTest`.

## Certificates

- **`AgentCertificate::create`** gives the same certificate as `openssl req -x509` with the
  `agent_cert` profile in `agent-check`: only the serial, dates and signature differ.
- **`CertificateInfo::subject_uid`** is the node id. A subject with several `UID` is
  refused, because readers would disagree: relayd takes the first `UID`, the webapp the
  first attribute of any type.

## Files

**Only the first matching PEM block of a file is read**, as the `openssl` commands do. What
comes before or after it is ignored, and is lost when the file is rewritten, unless it is a
private key in a public key or certificate file: that one is never replaced.

**On Linux, files are only trusted if nobody else could have modified them.** They are read
and written through `rudder_commons::fs`, with the strict policy of `safefs`: the file and
all its parent directories must belong to root or to the current user, and must not be
writable by group or others. Symlinks are followed if they belong to them too. On top of
this policy:

- a private key must only be accessible to its owner. `RsaPrivateKey::read` refuses it
  otherwise, and `identity::ensure` fixes its mode, as `agent-check` does. It reports it
  (`PermissionsFixed`), because the key may have been copied;
- a private key that others could have *modified* is never fixed, as it may not be the
  agent's any more. Neither is a directory: nothing is written there;
- a private key is only created where there is nothing. Other writes replace the file
  atomically.

**Elsewhere, file access is plain `std`.** Before the crate is used on Windows, it still
needs a restrictive ACL on the private key, which inherits the one of its directory, and a
check of the files it reads.
