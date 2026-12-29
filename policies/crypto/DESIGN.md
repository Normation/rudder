# `rudder_crypto` — design notes

Shared cryptographic primitives for the agent and the relay, on a pluggable backend:
OpenSSL, or pure Rust (RustCrypto).

This file records the design decisions and what has to be settled before the crate is
used.

## Purpose

Code in the agent (`policies/`) and the relay (`relay/sources/`) should go through a
single implementation for the cryptographic operations they share. Two
implementations of the same check can disagree, and any disagreement can be used to
bypass authentication.

## Decisions

- **Pluggable backends, behind one trait** (see [Backends](#backends)): `OpenSsl` (the
  `openssl` crate `0.10`, the version `relayd` uses; default) and `RustCrypto` (pure
  Rust, for builds without OpenSSL), each behind the Cargo feature of the same name.
  Everything that decides what is acceptable is written once, above the trait, so the
  backends cannot disagree on it. TLS in this workspace still goes through OpenSSL and
  native-tls; rustls is not part of this.
- **No `unsafe` in the crate but the Windows file FFI.** The S/MIME framing is the
  crate's own, so the OpenSSL backend no longer calls `openssl-sys`.
- **Naming:** the directory is `policies/crypto/` and the package is `rudder_crypto`.
  Shared libs use underscores (`rudder_commons`, `rudder_cli`), and the `rudder_`
  prefix avoids a clash with generic `crypto` crates.
- **CI:** the crate is a workspace member, and `policies/Makefile` (`check`) runs its
  tests with both backends (`FEATURES=rustcrypto`, added to the default `openssl`).
  `make lint` runs clippy with the default features only, so the `rustcrypto` code is
  not linted there: run
  `cargo clippy -p rudder_crypto --all-targets --features rustcrypto -- --deny warnings`.

## Backends

A backend implements `backend::Backend`: the primitives of a cryptographic library, and
nothing that decides. It is a type without values, passed as a type parameter, so the
choice costs nothing at run time (static dispatch, no `dyn`, no allocation):

```rust
use rudder_crypto::{agent::{self, AgentFiles}, backend::{OpenSsl, RustCrypto}, cms};
use rudder_crypto::{certificate::AgentCertificate, key::rsa::RsaPrivateKey};

let checked = agent::check::<OpenSsl>(&AgentFiles::standard())?;
let key = RsaPrivateKey::<RustCrypto>::read(key_path)?;
let certificate = AgentCertificate::<RustCrypto>::read(certificate_path)?;
// The backend is inferred from the key and the certificate.
let signed = cms::sign_report(report, &key, &certificate)?;
```

`DefaultBackend` is `OpenSsl` when its feature is enabled, `RustCrypto` otherwise. The
types that hold backend values are generic (`RsaPrivateKey<B>`, `AgentCertificate<B>`);
the information types are not (`RsaKeyInfo`, `CertificateInfo`, `AgentConfig`), and
their functions take the backend as a parameter (`CertificateInfo::read::<B>(path)`).
A key and a certificate of different backends cannot be mixed: the compiler refuses.

| In the backend (`Backend`) | In the crate, the same for every backend |
|---|---|
| SHA-256, MD5 | `PublicKeyHash`, `CfengineKeyDigest`, base64 |
| Parse and write PEM keys and certificates | One PEM block per file, the accepted labels |
| Report a key's algorithm, modulus, exponent and SPKI | `RsaKeySize::MINIMUM`, "expected an RSA key" |
| Generate an RSA key; decrypt with a given passphrase | The agent key size, the legacy passphrases to try |
| Create the agent certificate (profile in the trait's doc) | The node id checks, the subject `UID` rule |
| Sign and verify a detached CMS SignedData over bytes | S/MIME framing and text canonicalization (`smime.rs`), the key-certificate match |
| | File access, `agent::read`, `agent::check` |

### `OpenSsl`

The system OpenSSL, as the agent's shell scripts call it, so what it writes is what they
write. It signs reports through `PKCS7_sign` (as `openssl smime -sign`) and verifies them
through `CMS_verify`, which reads both signer identifiers.

### `RustCrypto`

Pure Rust: `rsa 0.10`, `x509-cert 0.3`, `der 0.8`, `spki`, `pkcs1`, `pkcs8` (with
PBES2 decryption), `sha1`, `sha2`, `md-5`, `aes`, `des`, `cbc`. A build with
`--no-default-features --features rustcrypto` links no OpenSSL, on Linux or Windows.

Written in the crate, as no released RustCrypto crate does it:

- **traditional PEM encryption** (`Proc-Type: 4,ENCRYPTED`, `DEK-Info`, with
  `EVP_BytesToKey`), to remove the legacy passphrase from CFEngine keys (DES-EDE3-CBC)
  and Windows keys made before OpenSSL 3 (AES-CBC). Only read, never written;
- **detached CMS SignedData**, encoded and parsed directly with `der`: the `cms` crate
  for this generation of RustCrypto is still a release candidate (`0.3.0-rc.2`).

Where it differs from OpenSSL, it is stricter:

- PEM is RFC 7468: no headers (but on an encrypted `RSA PRIVATE KEY`), nothing after
  the block;
- certificates are parsed to RFC 5280 (`x509-cert`): a serial number over 20 bytes is
  refused;
- CMS is DER only. A signature must use SHA-256, SHA-384 or SHA-512 with RSA PKCS#1
  v1.5, and must have signed attributes with a message digest and a `data` content
  type, or none at all. The OpenSSL backend accepts any digest OpenSSL supports;
- a `UID` must be a UTF8String, PrintableString or IA5String.

And it writes a little differently: no S/MIME capabilities among the signed attributes
of a report (they advertise decryption algorithms, and the `pqc.md` profile drops them),
and an agent certificate serial of 19 random bytes rather than 159 bits. MD5 is always
available, so `cfengine_digest` is never `None`.

**Advisory to know about:** RUSTSEC-2023-0071 (Marvin, a timing side channel on RSA
private-key operations) lists `rsa >= 0.10.0` as patched on rustsec.org, but the advisory
text and GitHub's copy (GHSA-4grx-2x9w-596c) say no version fixes it. Here the private
key only signs (reports, the agent certificate), on the node, over content the node
chose; nothing decrypts, and the relay only verifies, which uses the public key. The
advisory concerns attackers who can time private-key operations over a network. Check
its state before shipping this backend: trivy will report it.

### Tests

Each test that touches the backend is a generic function, run once per enabled backend
by `backend_tests!` (`<module>::tests::openssl_backend::<name>` and
`...::rustcrypto_backend::<name>`). Fixtures are written by OpenSSL, a dev-dependency
even for a `rustcrypto`-only build, so the RustCrypto output is checked by an
independent implementation:

- certificates it creates are read back by OpenSSL, which checks the signature, the
  subject and issuer encoding, and the extensions with their order and criticality;
- reports it signs are verified by relayd's own path (`Pkcs7::from_smime`,
  `Pkcs7::verify` with relayd's flags);
- a certificate that names the signer (issuer, serial, subjectKeyIdentifier) but holds
  another key is refused, for both signer identifiers;
- the S/MIME rules are compared with OpenSSL's on line endings, NUL bytes and lines
  around OpenSSL's 1023-byte reads, for reports signed by the agent and by the crate.

## Model

- **`key`** holds what every algorithm shares. `PublicKeyHash` is the SHA-256 of the DER
  `SubjectPublicKeyInfo`. It identifies a key pair whatever the file format (the private
  key and its public key hash to the same value). It displays as `sha256//<base64>`,
  the HTTPS pinning format, and parses back from it (`policy_server_hash`,
  `POLICY_SERVER_KEY_HASH`). The `*_default_path()` functions give where a standard
  installation keeps the agent files (the agent key is also the server and relay key):

  | | Linux | Windows |
  |---|---|---|
  | `agent_private_key_default_path()` | `/var/rudder/cfengine-community/ppkeys/localhost.priv` | `C:\Program Files\Rudder\etc\ssl\localhost.priv` |
  | `agent_public_key_default_path()` | `/var/rudder/cfengine-community/ppkeys/localhost.pub` | none: the Windows agent keeps no public key file |
  | `agent_certificate_default_path()` | `/opt/rudder/etc/ssl/agent.cert` | `C:\Program Files\Rudder\etc\ssl\localhost.cert` |

  The Windows paths are hardcoded, as in `agentd` and `rudderc`: an agent installed
  elsewhere is not found.
- **`key::rsa`** reads RSA key files. `RsaKeyFile::read(path)` does the I/O and
  `RsaKeyFile::from_pem(bytes)` is the pure parse, which is what the tests exercise. A
  file is one of three nominal outcomes:
  - `Public(RsaKeyInfo)` or `Private(RsaKeyInfo)`, where the info is the size (bits),
    the public key hash and the CFEngine digest;
  - `EncryptedPrivate`: nothing more can be read without the passphrase. An encrypted
    PKCS#8 file does not even tell its algorithm.

  Anything else (other PEM types, other algorithms, keys below 2048 bits, malformed
  data) is an error.

  `RsaPrivateKey` holds a private key in memory, to create a key pair and its
  certificate (see *Creating the agent key and certificate*). Its `Debug` does not
  show the key.
- **`certificate`** reads X.509 certificates. `CertificateInfo::read(path)` and
  `CertificateInfo::from_pem(bytes)` give:
  - `subject_uid`: the `UID` attribute of the subject, where Rudder puts the node id.
    It is `None` without one (a user certificate in HTTPS + CA mode). A subject with
    several `UID` attributes is refused, because readers would disagree on the node id:
    relayd takes the first `UID`, the webapp the first attribute of any type;
  - `public_key_hash`: compare it with a key's `public_key_hash` to know whether the
    certificate was made for that key (what `agent check` does with the modulus).

  Validity dates are left out: under pinning, expiry is not a security control.

  A test reads the webapp's `CertificateTest` certificate (copied into
  `tests/files/`) and checks the node id and key hash that test pins.

### Creating the agent key and certificate

Same result as the Linux agent's `agent check` (`rudder-agent/share/commands/agent-check`):

- **Key pair:** `RsaPrivateKey::generate_agent_key()` makes a 4096-bit key
  (`RsaKeySize::AGENT`, as `cf-key -T 4096`); no other size can be generated.
  `write_private` writes PKCS#1 `RSA PRIVATE KEY` without a passphrase (what
  `localhost.priv` is once `agent check` has removed the legacy one). `write_public`
  writes PKCS#1 `RSA PUBLIC KEY` (`openssl rsa -RSAPublicKey_out`).
- **Certificate:** `AgentCertificate::read` and `from_pem` load an existing one (one
  block, RSA key of at least 2048 bits, the rest of the profile unchecked).
  `AgentCertificate::create(&key, node_id)` reproduces, with either backend,
  `openssl req -new -batch -sha256 -x509 -days 3650 -extensions agent_cert -subj
  "/UID=<node id>"` with `openssl-agent.cnf` (`rudder-packages`): X.509 v3, self-signed
  with SHA-256, a random 159-bit serial, subject and issuer `UID=<node id>` as a
  UTF8String, valid 3650 days from now (159-bit serial with OpenSSL, 19 random bytes with
RustCrypto), and the `agent_cert` extensions in their order
  (basicConstraints `CA:TRUE`, subjectKeyIdentifier, authorityKeyIdentifier with keyid
  and issuer, keyUsage digitalSignature, keyEncipherment, dataEncipherment, keyAgreement,
  keyCertSign; none critical). Checked when written by diffing `openssl x509 -text` of
  both certificates for the same key: only serial, dates and signature differ. The tests
  have OpenSSL read what each backend creates, and pin the extensions.
- **Files:** `write_*` create a new file with the permissions of its content (see
  *Reading and writing files*) and flush it to disk. An existing file is never
  replaced: the caller decides what to do with it first, as `agent check` moves the old
  certificate to a backup.

The same code runs on Linux and Windows, so both platforms get the same key and
certificate. See *Linux and Windows agents* for what this changes on Windows.

### The agent configuration (`agent::read`, `agent::check`)

Two entry points, both taking `AgentFiles` (`AgentFiles::standard()` for a standard
installation):

- **`agent::read`** changes nothing and returns an `AgentConfig`.
- **`agent::check`** repairs the identity, then returns what it did (`CheckActions`)
  and the `AgentConfig` it leaves.

`AgentConfig::problems()` lists what is wrong or not aligned. After `check`, what is
left needs a human.

#### The model

| Field | Values | Read from |
|---|---|---|
| `node_id` | `Found<String>` | `uuid.hive` |
| `transport` | `HttpsAndCfengine`, `HttpsOnly` | `https_only` in `agent.conf`, `POLICY_SERVER_HTTPS_ONLY` in `rudder.json` |
| `server_authentication` | `Pinned { pins, source }`, `NotAuthenticated`, `CaValidated(File \| SystemStore)` | `cert_validation` / `POLICY_SERVER_CERT_VALIDATION`, `POLICY_SERVER_KEY_HASH`, `policy_server_hash`, `policy_server_ca.pem` |
| `identity` | private key (info and `KeyFileState`), public key (Linux), certificate, each a `Found` | `localhost.priv`, `localhost.pub`, `agent.cert` / `localhost.cert` |
| `https_client` | `Identity`, `Dedicated { certificate_exists, key_exists }` | `agent-http.cert`, `agent-http.key` |

**How the settings combine** (as `rudder-client` and `Invoke-RudderClient` do):

- A flag set in either `agent.conf` or `rudder.json` applies. The server can make the
  agent stricter, and so can a local setting; `rudder-client` writes the local one as
  soon as the server's is set. `read` does not write it.
- Pins from the policies win over the stored ones. With neither, the server is
  `NotAuthenticated`: the agent trusts what its first policies tell it.
- In CA mode, `policy_server_ca.pem` is used when it exists, the system store otherwise.

**Errors and fail-closed reading:**

- Settings that cannot be read, that others could modify, or that hold an unknown value
  (`https_only=yes`, a malformed pin) are an **error** for both entry points. They
  decide how the server is authenticated, so nothing sound can be reported without
  them.
- Identity files are `Found::{Missing, Invalid(reason), Valid}`, so one broken file
  does not hide the others.

**Split HTTPS client.** `agent-http.cert` and `agent-http.key` come from the user's
PKI. Only their presence is checked: their content (any key algorithm, a certificate
chain) is the user's, passed to curl as is. The agents choose them differently, so the
rule is a field of `AgentFiles` (`HttpsClientRule`):

| | Linux (`WhenPresent`) | Windows (`WithCaValidation`) |
|---|---|---|
| Pinning | dedicated files if `agent-http.cert` exists, otherwise the identity | identity |
| HTTPS + CA | same as pinning | dedicated files, required (`rudder-client` fails without them) |

On Linux in CA mode without `agent-http.cert`, the agent presents `agent.cert`. That is
not reported as a problem: the user's PKI may have issued it for the agent key.

#### What `check` repairs

`check` does what `check_and_fix_keys` does in `agent-check`, on both platforms.
`CheckReport::new_key_pair()` tells the caller to send an inventory. The node id must
exist: `check` does not create it, unlike `agent check -u`.

The private key is the node's identity, so the rules differ between it and the files
derived from it:

| | Missing | Encrypted with a legacy passphrase / readable by others | Others could modify it, unreadable, too small, wrong kind of key | Made for another key or node | Otherwise |
|---|---|---|---|---|---|
| Private key | Created (`Created`) | Rewritten, same key (`PassphraseRemoved`, `PermissionsFixed`) | **Error**, file untouched, nothing derived | | `Kept` |
| Public key | Created | | Replaced (`Invalid`) | Replaced (`KeyMismatch`) | `Kept` |
| Certificate | Created | | Replaced (`Invalid`) | Replaced (`KeyMismatch`, `NodeIdMismatch`) | `Kept` |

- **A private key is never regenerated** when it exists: a new key silently changes
  the node's identity, which the server only accepts again through a reset or the
  node update API. A human decides.
- **A private key at the public key path is an error**, not overwritten: it may be
  another key pair's only copy.
- **Alignment is checked by `PublicKeyHash`**, so a public key in another format (SPKI)
  for the right key is kept. Certificates are not renewed on expiry, as under pinning
  expiry is not a control.
- **Settings and the dedicated HTTPS files are never changed**: they belong to the
  server and to the user.
- Replacements are atomic (`file::replace`). **No backup is made:** the caller does it
  first if it needs one, as `agent check` keeps the old certificate. Restoring missing
  files from backups, which `agent check` also does, is the caller's job too.

### Report signatures (`cms`)

`cms::sign_report(report, &key, &certificate)` signs a run report exactly as agents do
today. `cms::verify_report(message, &signers)` verifies it with relayd's flags, and also
reads the signer identified by key that agents will move to. pqc.md asks for one
implementation for both sides, so that signer and verifier cannot parse differently.

**Signing: today's format.** The output of `openssl smime -sign -text -nocerts`
(`report.sh`, `Format-RudderReportFile.ps1`):

- an S/MIME `multipart/signed` message with the report in clear and the signature
  detached;
- `-text` adds a `text/plain` header and turns line endings into CRLF, so
  `verify_report` returns the report with CRLF line endings;
- SHA-256 and RSA PKCS#1 v1.5, the defaults for an RSA key;
- the usual signed attributes, the signer identified by issuer and serial number, and
  no certificate in the message.

The S/MIME framing and the `-text` canonicalization are the crate's (`smime.rs`), the
same for both backends, which sign and verify the detached CMS over bytes (see
[Backends](#backends)). The OpenSSL backend signs through OpenSSL's PKCS#7 functions, as
`openssl smime` does: a PKCS#7 SignedData is a CMS SignedData of version 1. Checked
against the agent's output: the structure is the same as `openssl smime`'s for the same
key and report (apart from the signing time and the signature), and `openssl smime
-verify` accepts it. The tests have relayd's path verify what both backends sign.

**Verification: both signer identifiers.** The OpenSSL backend goes through the CMS API
(`CMS_verify`); the RustCrypto backend reads both forms itself.

| Signer identified by | Produced by | relayd today (PKCS#7 API) | `verify_report` (both backends) |
|---|---|---|---|
| issuer + serial (SignerInfo v1) | `openssl smime -sign`, `sign_report` | verifies | verifies |
| subjectKeyIdentifier (SignerInfo v3) | `openssl cms -sign -keyid` | **parse error**: PKCS#7 has no field for it | verifies |

- **Why it matters: rotation.** A certificate reissued for the same key keeps its
  subjectKeyIdentifier but gets a new serial. With issuer and serial number, its
  reports stop verifying. With `-keyid`, they keep verifying. The tests cover both
  cases with relayd's fixtures, whose `-other` certificate is such a reissue.
- **Signing with `-keyid` waits for the verifiers.** Every relayd that verifies reports
  (the root, and relays that write reports to the database) must read the CMS form
  before any agent produces it. With today's relayd, every such report would be
  rejected. The order is:
  1. relayd verifies through `verify_report`;
  2. agents sign with the signer identified by key, once every verifier is upgraded
     (servers before relays before agents).
  
  Only `openssl cms` has `-keyid`: `openssl smime` refuses the option. Agent
  certificates carry a subjectKeyIdentifier (`openssl-agent.cnf`), as do all the
  certificates checked.
- **The verification flags are relayd's:**
  - certificates in the message are ignored (`NOINTERN`);
  - the signer certificate is not verified as a chain (`NOVERIFY`), since the caller
    gives the node's known certificates, which are pinned;
  - `TEXT` requires the `text/plain` header and removes it;
  - a message without content next to the signature is refused;
  - the caller bounds the message size.
- **The S/MIME framing follows OpenSSL's** (`asn_mime.c`), so the crate reads what
  relayd reads and writes what the agent writes. OpenSSL handles text a "line" at a
  time, a line being what `BIO_gets` returns with a 1024-byte buffer: up to a `\n`, or
  1023 bytes. Each line loses its trailing CRs and LFs, and lines that had a `\n` are
  joined by CRLF, when signing (`SMIME_crlf_copy`) and when splitting the parts
  (`multi_split`). `smime.rs` follows that to the 1023-byte reads. MIME headers: names
  and values compared lowercase, folded lines, quoted parameters; comments in headers
  are not supported. Doing the framing in the crate removed the `unsafe` call to
  `SMIME_read_CMS` the OpenSSL backend needed (the `openssl` crate's CMS reader drops
  the detached content).

**Not yet the strict CMS profile of `pqc.md` phase 2:**

- The digest algorithm is only checked by the RustCrypto backend (SHA-256, SHA-384,
  SHA-512); the OpenSSL backend accepts what OpenSSL does (relayd's `FIXME`).
- Agents do not sign with the signer identified by key yet (see above).
- The profile also requires PSS and SHA-512, and forbids S/MIME capabilities.

Signing to the profile needs, with OpenSSL, `CMS_sign` with `CMS_USE_KEYID` and PSS set
through the signer context, which the `openssl` crate does not wrap (`openssl-sys`). The
RustCrypto backend writes the SignerInfo itself: a version 3 one with the key identifier,
and `rsa::pss`, are a small change there.

### Removing legacy passphrases

`RsaPrivateKey::remove_legacy_passphrase(path)` rewrites a private key encrypted with
one of the two constant passphrases agents have used (`LegacyPassphrase`):

- `Cfengine` (`"Cfengine passphrase"`): legacy Linux keys, which `agent check` already
  decrypts with `openssl rsa`;
- `RudderDsc` (`"Rudder-dsc passphrase"`): every Windows key today.

Every installation shared the same passphrase, so it protected nothing. Following
`docs/security/pqc.md` (phase 2), keys are stored unencrypted, protected by file
permissions only, on both platforms. The function returns `NotEncrypted` (file left
untouched) or `Removed(passphrase)`, and fails on any other passphrase. It accepts the
formats both agents wrote: encrypted PKCS#1 (3DES or AES-256) and encrypted PKCS#8
(`openssl genrsa -aes256` with OpenSSL 3).

- **The old file may be readable by others, but not writable.** Windows keys get their
  ACL from the installation directory today, and the constant passphrase never hid
  them, so refusing readable files would block the migration without protecting
  anything. A file others could write is refused: its key may not be the agent's own.
- **Atomic replacement.** The unencrypted key goes to a new file in the same
  directory, created with private permissions (`0600`, or the protected DACL), then
  renamed over the old one: the key file is never missing, never half-written, and the
  old permissions are not kept. On Unix the directory is synced after the rename.

`RsaPrivateKey::from_pem` and `read` refuse an encrypted key, pointing to this function.

### Linux and Windows agents

What the agents do today, from `rudder-agent/share/commands/agent-check` and
`rudder-agent-windows/.../Invoke-RudderAgentCheck.ps1`:

| | Linux | Windows |
|---|---|---|
| Key creation | `cf-key -T 4096` | `openssl genrsa -aes256 4096` |
| Private key at rest | Unencrypted PKCS#1 (`agent check` strips the legacy `"Cfengine passphrase"`) | Encrypted with the constant `"Rudder-dsc passphrase"`: PKCS#8 with OpenSSL 3, PKCS#1 + AES-256 before |
| Private key permissions | `0600` in a `0700` directory, set by `agent check` | Not set: inherited from the installation directory |
| Public key file | `ppkeys/localhost.pub`, PKCS#1 | None |
| Certificate path | `/opt/rudder/etc/ssl/agent.cert` | `C:\Program Files\Rudder\etc\ssl\localhost.cert` |
| Certificate extensions | basicConstraints `CA:TRUE`, subjectKeyIdentifier, authorityKeyIdentifier (keyid, issuer), keyUsage with keyAgreement | basicConstraints `CA:TRUE`, keyUsage without keyAgreement, subjectKeyIdentifier; no authorityKeyIdentifier |
| Other uses of the passphrase | | `curl --cert ...:Rudder-dsc passphrase`, report signing (`Format-RudderReportFile.ps1`, `Write-SignedRudderFile.ps1`) |
| Backups | `/var/backups/rudder/` | `C:\Program Files\Rudder\backups\etc\ssl\` |

What this crate does, on both: an unencrypted PKCS#1 private key; the Linux
certificate profile; permissions set at creation and checked on read (`0600`/`0644`
on Unix, a protected DACL on Windows, see below). On Windows, this means:

- **No passphrase.** `remove_legacy_passphrase` migrates existing keys. The PowerShell
  scripts still pass `-passin`/`--cert ...:passphrase`. The `openssl` command ignores
  `-passin` for an unencrypted key (checked with `req` and `smime -sign`); curl's
  behaviour has not been checked. The scripts should stop passing it.
- **Restrictive ACLs**, set and checked by the library, as `pqc.md` requires. The key
  backups in `backups\etc\ssl\` are not covered yet: they keep their inherited ACL.
- **Certificate profile:** a certificate created here carries keyAgreement and an
  authority key identifier, which Windows agents never had. Nothing in Rudder reads
  either today (pinning ignores them); keyAgreement is meaningless for RSA keys in TLS
  1.3, but harmless.
- **A public key file** is only written if a caller asks for it
  (`agent_public_key_default_path()` exists on Unix only).

### Minimum RSA key size

Every RSA key this crate reads or loads must be at least 2048 bits
(`RsaKeySize::MINIMUM`), as `docs/security/pqc.md` (phase 1) requires wherever a node
key enters the server. `RsaKeySize` cannot hold a smaller value, and its constructor is
the one check all paths go through: public and private key files, `RsaPrivateKey`
(so no certificate is made for a weak key), `remove_legacy_passphrase`, and the RSA key
of a certificate. A certificate with a key of another algorithm (a user certificate in
HTTPS + CA mode) is not affected. The error names the size and says to replace the key
pair.

2048 is the size of agents installed before 4.3, never rotated: they keep working.
Moving to 3072 is left for a major release. This is stricter than today's agents and
server, which accept any size; an encrypted key's size is only known once decrypted.

### CFEngine key digest (MD5)

`CfengineKeyDigest` is the MD5 of the RSA modulus then the exponent, each as minimal
big-endian bytes (`BN_bn2bin`), as computed by CFEngine's `HashNewFromKey`. It displays
as `MD5=<hex>`, the form used in `ppkeys/root-MD5=<hex>.pub` and `admit_keys`.

- **For CFEngine interoperability only.** MD5 is not allowed in Rust code otherwise
  (`security.md`); this use is the inherited CFEngine key id listed in
  `cryptography.md`. It names a key, it does not authenticate one: compare keys by
  `PublicKeyHash`, never by this digest.
- **Same computation as the webapp** (`Certificate.cfengineMd5Digest` in
  `inventory-api`). A test reads the key of the webapp's test certificate and checks
  both digests against the values `CertificateTest` pins, so the two implementations
  cannot drift apart unnoticed.
- **Optional.** `RsaKeyInfo::cfengine_digest` is `None` when the backend cannot compute
  MD5, as OpenSSL with its FIPS provider (any failure of the MD5 computation counts).
  The digest only matters for talking to CFEngine, so it must not prevent reading a key.
  RustCrypto always computes it. (CFEngine itself switches to `SHA=` digests in FIPS
  mode.)

### One PEM block per file

Every file holds **exactly one PEM block, starting on its first line** (`pem.rs`).
OpenSSL reads the first block it accepts and skips the rest of the file, so without
this rule a file could hold more than what was checked: a public key followed by a
private key would be read as public, and its permissions checked for a public key; a
second certificate, or one hidden after a malformed `BEGIN` line (the bypass of PR
7631), would be invisible to us and visible to another reader.

### Accepted formats

The label of the block decides the parser:

| Label | Format | Produced by |
|---|---|---|
| `RSA PUBLIC KEY` | PKCS#1 | CFEngine (`localhost.pub`) |
| `PUBLIC KEY` | SPKI | OpenSSL default |
| `RSA PRIVATE KEY` | PKCS#1 (traditional), optionally encrypted | CFEngine (`localhost.priv`) |
| `PRIVATE KEY`, `ENCRYPTED PRIVATE KEY` | PKCS#8 | OpenSSL default |
| `CERTIFICATE` | X.509 | `openssl req -x509` in `rudder agent check` (`agent.cert`) |

### Encrypted keys and the passphrase prompt

Without an explicit callback, OpenSSL asks for the passphrase of an encrypted key on the
terminal. The OpenSSL backend always parses private keys with a callback that refuses,
and "the callback was called" is how it detects an encrypted key: OpenSSL itself says
the key is encrypted, instead of a second parser of the PEM headers. The RustCrypto
backend has no prompt; it detects an encrypted key by its label (`ENCRYPTED PRIVATE
KEY`) or its `Proc-Type: 4,ENCRYPTED` header.

There is no general passphrase parameter: an encrypted key is either a legacy one, to
migrate with `remove_legacy_passphrase`, or refused.

### Reading and writing files (`file`)

Every `read` goes through `ReadFile`, every `write*` through `file::create`, and
passphrase removal through `file::replace`. The rules are the same on both platforms;
`file/unix.rs` and `file/windows.rs` implement them.

**Trusted accounts:** `root` and the effective user on Unix; SYSTEM, the Administrators
group and the user of the process on Windows. The agent runs as one of them.

| Content | Who else may access it | Unix | Windows |
|---|---|---|---|
| Private key (encrypted or not) | Nobody | `mode & 077 == 0` | No allow ACE for an untrusted account |
| Public key, certificate | Read only | `mode & 022 == 0` | No write right (data, attributes, delete, DACL, owner, generic write/all) for an untrusted account |

In both cases the owner must be a trusted account: anyone else could have written the
file. A violation is an error, so the check fails closed.

Reading:

- **refuses symlinks:** `O_NOFOLLOW` on Unix, `FILE_FLAG_OPEN_REPARSE_POINT` on Windows
  (the link itself is opened, and fails the regular file check);
- **takes the permissions from the opened handle** (`fstat`, `GetSecurityInfo`), so
  the check applies to the bytes that were read even if the path is swapped in between
  (no TOCTOU between check and read);
- **checks against the parsed content**, not the file name;
- on Windows, **errs on the side of "too open"**: a NULL DACL, or an ACE type the check
  does not compute (object, callback, conditional), counts as granting everything;
  deny ACEs are ignored, which can only overestimate access; inherit-only ACEs do not
  apply to the file and are skipped;
- **reads at most 64 KiB into one buffer allocated up front** and wrapped in
  `zeroize::Zeroizing`. The buffer is never grown, because a reallocation would leave
  copies in freed memory that zeroization does not reach. Both backends clear the key
  material they hold when the key is dropped (OpenSSL when it frees the key, `rsa` by
  zeroizing); the PEM bytes passed to `from_pem` by other callers are theirs to wipe.

Writing (`create`) uses an exclusive creation, which also refuses a symlink at the
path: `O_CREAT | O_EXCL | O_NOFOLLOW` with mode `0600`/`0644` on Unix (the umask can
only narrow it), `CreateFileW(CREATE_NEW)` on Windows with a protected DACL, so nothing
is inherited from the directory:

- private: `D:P(A;;FA;;;SY)(A;;FA;;;BA)`, full control for SYSTEM and Administrators;
- public: the same, plus `(A;;FR;;;WD)`, read for Everyone.

The owner is the process's default owner: SYSTEM for a service, Administrators for an
elevated administrator. A file left by a failed write is removed. `replace` writes a
new file with a random name next to the target, then renames it over the target.

Not covered: the parent directories. Symlinks are only refused in the last component,
so the directories on the path must be trusted (`ppkeys/` is `700`, owned by root; the
Rudder installation directory on Windows). A full check means walking each component,
as CFEngine's `safe_open` does.

## Things to know

### Windows code is type-checked, not run

No Windows toolchain runs here, and CI builds this crate on Linux only. The Windows
code (`file/windows.rs`, all FFI) compiles and passes clippy for
`x86_64-pc-windows-gnu`, by pointing `openssl-sys` at the host headers (nothing is
linked by `cargo check`):

```bash
OPENSSL_LIB_DIR=/usr/lib/x86_64-linux-gnu OPENSSL_INCLUDE_DIR=/usr/include \
CC_x86_64_pc_windows_gnu=gcc CFLAGS_x86_64_pc_windows_gnu="-I/usr/include/x86_64-linux-gnu" \
cargo clippy --target x86_64-pc-windows-gnu -p rudder_crypto --all-targets --features rustcrypto -- --deny warnings
```

The library alone with the RustCrypto backend needs no OpenSSL headers:
`cargo clippy --target x86_64-pc-windows-gnu -p rudder_crypto --lib --no-default-features --features rustcrypto`.

Its tests have never run. The ones that create then read back a file need an elevated
session (GitHub's Windows runners are), since the DACL only grants SYSTEM and
Administrators. Run them on Windows before relying on this code.

### Windows builds

The agent and the module types also build for `x86_64-pc-windows-gnu`, and they run
on x86_64, aarch64 and armv7. Until now only `relayd`, which is Linux-only, depended
on openssl, so no `policies/` crate has needed it on Windows. Before a crate that
builds for Windows depends on this one, choose one of:

- the `rustcrypto` backend, which needs nothing from the build images (see
  [Backends](#backends) for how it differs, and the advisory to check);
- the `vendored` feature of `openssl` (OpenSSL built from source; heavier builds, and
  we then ship and patch our own OpenSSL), or
- a system or bundled OpenSSL for the Windows target, wired into the build images.

Whichever is chosen, add this crate's tests to the Windows CI job
(`.github/workflows/ci.yml`).

## Rules that apply to this crate

These come from
[`security-model.md` §5](../../.claude/skills/rudder-principles/security-model.md).
The most relevant ones:

- Update [`docs/security/cryptography.md`](../../docs/security/cryptography.md) **in the
  same change** as any addition, removal or change of a primitive, key, signed format or
  trust anchor.
- Add no new primitive, format or protocol without a design discussion. Take algorithms
  from an allowlist, reject anything else when parsing, and never fall back to a default.
- Authenticate positively: return a "verified" value that only the check can construct,
  and never treat the absence of an error as success.
- Verify, then use only what was verified: pass on the verified bytes or the parsed
  value, never the raw input.
- Compare secrets in constant time, and generate them only from a CSPRNG: OpenSSL's
  (`openssl::rand`), or the OS's (`getrandom`), as the backends do.
