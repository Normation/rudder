# Rudder PQC roadmap

Dec 12, 2026 · @Alexis Mousset

| Version | Goals |
| --- | --- |
| 10.0 | Hybrid key exchange, cryptographic agility |
| 10.1 | Hybrid signatures |
| 10.2 | Policy signing |
| Later | Hybrid authentication |

## Regulatory and industry context

The roadmap follows ANSSI's recommendations, and the December 2026 announcements from NSA and Google confirm its direction.

**ANSSI (France).** Its [opinion of 4 December 2026](https://cyber.gouv.fr/actualites/avis-de-lanssi-sur-avancees-permises-par-lia-et-leur-impact-sur-la-cryptographie/), published after Anthropic's papers on lattice cryptography, restates its recommendations:

- Migrate all sensitive systems to post-quantum cryptography by the end of 2030, and deploy no product without it after that date. ANSSI qualification requirements will include the quantum threat from 2027 for the most critical products, from 2028 for the others.
- Use hybridation, to avoid security regressions and diversify security assumptions. It is mandatory in the regulated perimeter; only hash-based signatures (SLH-DSA, XMSS, LMS) are exempt ([FAQ](https://cyber.gouv.fr/enjeux-technologiques/cryptographie-post-quantique/faq-pqc/)).
- Choose the highest security parameter sets possible.
- Design crypto-agile systems, able to replace one mechanism with another when needed.

Reference documents: [ANSSI-PG-083](https://messervices.cyber.gouv.fr/documents-guides/anssi-guide-mecanismes-crypto-3.00.pdf) on choosing and sizing cryptographic mechanisms (March 2026), [ANSSI-FT-115](https://messervices.cyber.gouv.fr/documents-guides/transition_post_quantique_tls_1_3.pdf) on the post-quantum transition of TLS 1.3 (February 2026), and [ANSSI views on crypto-agility](https://messervices.cyber.gouv.fr/guides/ANSSI-views-on-crypto-agility) (January 2026).

**NSA (United States).** On 2 December 2026, the [advisory PP-26-4956](https://www.nsa.gov/Press-Room/Press-Releases-Statements/Press-Release-View/Article/4662430/nsa-advises-immediate-transition-to-post-quantum-cryptography-to-protect-nation/) asked National Security Systems owners and vendors to immediately accelerate the migration. Its priorities include TLS 1.3 with post-quantum or hybrid key exchange without fallback to classical-only handshakes, and re-signing software and certificates with post-quantum signatures. CNSA 2.0 requires ML-KEM-1024, ML-DSA-87, and LMS or XMSS for software and firmware signing. New NSS acquisitions must support it from 1 January 2027, and non-compliant equipment is phased out by the end of 2030 ([summary](https://www.encryptionconsulting.com/nsa-pqc-advisory-cnsa-2-0-2027-deadline/)). A [joint ONCD, NSA and CISA statement](https://www.nsa.gov/Press-Room/Press-Releases-Statements/Press-Release-View/Article/4662453/joint-statement-from-oncd-nsa-and-cisa-on-recent-advances-in-cryptographic-and/) the same day judged recent AI-driven findings not an immediate, widespread threat.

**Google Chrome.** Chrome [will stop trusting](https://blog.google/security/keeping-https-connections-safe-in-chrome/) CA keys using ECDSA P-256 from 15 March 2027, and asks operators to adopt X25519MLKEM768.

**How Rudder maps to these.** Hybrid everywhere (RSA-4096 + ML-DSA-87, SecP384r1MLKEM1024), highest signature level (ML-DSA-87, as in CNSA 2.0), crypto-agility as a 10.0 goal, and a strict mode that blocks classical-only key exchange. Key exchange prefers SecP384r1MLKEM1024 (ML-KEM-1024, as in CNSA 2.0), and keeps X25519MLKEM768 for clients such as browsers that only offer it.

## Goal and context

Rudder moves to post-quantum cryptography in six phases: hybrid key exchange first, then a shared Rust library using CMS, then hybrid RSA-4096 + ML-DSA-87 signatures enforced node by node.

Schedule: phases 1 and 2 ship with Rudder 10.0, phase 3 with 10.1. Phase 4 ships with 10.2. Phases 5 and 6 have no target version yet.

Starting point, according to [Rudder's cryptography specification](https://github.com/Normation/rudder/blob/master/docs/security/cryptography.md):

- A single RSA-4096 key pair per node is used for TLS (HTTPS, CFEngine), inventories, reports and shared files.
- Inventories and shared files use the custom `rudder-signature-v1` format (RSA PKCS#1 v1.5, SHA-512). Only reports use S/MIME (CMS).
- Agent certificates are self-signed, valid for 10 years, and pinned.
- Oldest agent still supported: 9.1.

[PR #7705](https://github.com/Normation/rudder/pull/7705) proposes `rudder_crypto`, the shared library for phases 1 and 2. It adds the crate and its tests. The agents and relayd still use their existing implementations.

## Phase 1: hybrid key exchange (10.0)

Hybrid ML-KEM groups protect traffic recorded today against future quantum decryption. This is the priority.

- **OpenSSL 3.5 for TLS.** Done on Linux. Windows hybrid key exchange still depends on shipping an HTTPS client with OpenSSL 3.5. The choice of signing backend in `rudder_crypto` is independent of the TLS stack. The crate reads transport settings but provides no HTTPS client.
- **Server-side TLS groups, driven by the webapp's post-quantum enforcement level (see below).**
  - Default mode: `SecP384r1MLKEM1024:X25519MLKEM768:X25519`, which prefers hybrid and falls back to classical for older agents.
  - Strict mode: `SecP384r1MLKEM1024:X25519MLKEM768` only, enabled by the administrator once the whole fleet is up to date.
- **Logging of the negotiated group** for each connection, to see which nodes strict mode would block.
- **Stack-by-stack check**: Apache, `cf-serverd`, curl, relayd (reqwest on OpenSSL), Windows agent. Any explicitly configured group list excludes ML-KEM despite OpenSSL 3.5. The key\_share in a network capture is the proof.
- **Minimum RSA key size: 2048 bits.** `rudder_crypto` rejects smaller RSA keys when loading keys and certificates. The server still accepts any size. Apply the same minimum at first inventory (trust on first use), in the node creation and update APIs, and when writing `nodescerts.pem` and `allnodescerts.pem`. The move to a 3072-bit minimum stays for a future major release.
- **Key information in the web interface, and possibly the API.** For each node: key algorithm and size, SHA-256 fingerprint of the public key, key status (certified or undefined), and certificate expiry date. Later phases add the ML-DSA key, the "hybrid seen" flag and the last negotiated TLS group. Administrators find the RSA-2048 nodes to rotate, and see which nodes a higher enforcement level would block.

Residual risk: 9.1 agents that ship an OpenSSL older than 3.5 stay on classical key exchange until they are upgraded.

## Phase 2: shared Rust library (10.0)

`rudder_crypto` shares key handling, certificate checks and S/MIME framing between Linux and Windows agents and relayd. Its [design](https://github.com/Normation/rudder/blob/07764619f3de0c11546be37015c59d8bab11e181/policies/crypto/DESIGN.md) provides two backends, OpenSSL (default) and RustCrypto (pure Rust). Each implements detached CMS separately. Phase 2 must enforce the same signature rules across both.

**Report rollout**

1. **Keep signing in the current format.** The proposed `sign_report` writes detached S/MIME with RSA PKCS#1 v1.5, SHA-256 and the certificate issuer and serial number. Both backends of `verify_report` also read subjectKeyIdentifier (`-keyid`). Today's PKCS#7 reader in relayd cannot parse it.
2. **Upgrade verifiers first.** Integrate `verify_report` into relayd on the root server and every relay that writes reports to the database. Test both backends against legacy reports and the new profile below before enabling new signatures.
3. **Switch agents to the new profile** once every report verifier on their path supports it. Identifying the signer by subjectKeyIdentifier lets reports survive certificate reissuance for the same key.

**Agent identity**

- Integrate the library's RSA key and certificate checks into `rudder agent check`. The library generates 4096-bit RSA keys, stores them without a passphrase and can remove legacy passphrases from existing keys. Backup and restore remain the caller's responsibility.
- Add generation of a dedicated ML-DSA-87 signing key and a self-signed certificate with the same `UID` as the RSA certificate. Send the certificate in the inventory. Signing with this key starts in phase 3.
- On Windows, the library creates private keys with restrictive ACLs (SYSTEM and Administrators only) and checks permissions on read. Extend protection to backups, remove passphrase arguments from the agent scripts and test the migration on Windows.

Inventories and shared files stay in `rudder-signature-v1` in this phase. Shared files move to CMS in phase 3. Inventories can opt in to hybrid CMS from install in phase 3, and move to CMS by default later.

**Target CMS profile for new reports**

- RSA-PSS with SHA-512 in phase 2. Phase 3 adds ML-DSA-87. The verifier binds the algorithm to the key.
- Require `signedAttrs` and subjectKeyIdentifier. Omit S/MIME capabilities.
- No CAdES attribute (`-cades` never used): it binds the signature to the exact certificate fingerprint, which would break rotation by reissuance. With pinned certificates and `-keyid`, it adds almost nothing.
- Keep accepting the legacy report format from 9.1 agents throughout phase 2. Reject signatures outside the two profiles.

The PR leaves digest selection to OpenSSL during verification. RustCrypto accepts SHA-256, SHA-384 and SHA-512 with PKCS#1 v1.5 only. Both backends still need a common allowlist. Signing with PSS and `-keyid` may require `openssl-sys` for OpenSSL and changes to RustCrypto's CMS encoder.

**Server side**

- The ML-DSA key is enrolled only from an inventory verified with an already certified RSA key, never while the RSA key is undefined. The self-signature of the ML-DSA certificate serves as proof of possession.
- The ML-DSA key is stored in LDAP with its own status, and a "hybrid seen" flag set on the first valid hybrid signature (see phase 3).
- The key lifecycle covers the ML-DSA key:
  - *Reset security token* clears the ML-DSA key and the "hybrid seen" flag. It is the only way back to RSA only: explicit and logged.
  - The node update API accepts an ML-DSA certificate next to the RSA one.
  - A reinstalled node re-enrolls through the reset, as for its RSA key today.
  - `rudder agent check` backs up and restores the ML-DSA key with the RSA key.
- Two verification paths are kept as long as 9.1 is supported: `rudder-signature-v1` and RSA S/MIME.

## Phase 3: hybrid RSA + ML-DSA-87 signatures (10.1)

Each file carries two SignerInfos in the same CMS structure: RSA-4096 and ML-DSA-87. It is valid only if both are.

1. **Issuance.** Enable dual signatures on reports only after all report verifiers on the path support both keys. Both backends in PR #7705 require every SignerInfo to verify, so an RSA-only verifier cannot be assumed to ignore the ML-DSA signer. Shared files follow the rollout below. Inventories stay RSA-only until they move to CMS.
2. **Node-by-node enforcement.** Once the server has received a valid hybrid signature from a node, it requires hybrid signatures from that node. Enrolling the ML-DSA key is not the trigger: 10.0 agents send the key but do not sign in hybrid mode, and would otherwise be rejected by a 10.1 server. An attacker can no longer push it back to RSA only, and there is no need to wait for the whole fleet.
3. **RSA padding.** Decide how to restrict PKCS#1 v1.5, which phase 2 still accepts from every node for legacy reports. One option, on the same principle as the hybrid trigger: once a node has sent a valid PSS signature, v1.5 is rejected from that node.
4. **Shared files.** They move from `rudder-signature-v1` to CMS, signed by the shared library and verified in relayd, directly with hybrid signatures under the same node-by-node rule. Enabled only when policies state that every relay on the path reads CMS, since relays verify these files: they must run 10.1 first. The signed attributes carry the source and target node UUIDs and the file ID, which the current format leaves unsigned: a signed file can no longer be redirected to another target.
5. **Hybrid inventories from install, opt-in.** An agent configuration option makes a newly installed agent sign all its inventories in hybrid CMS, from the very first one. The webapp verifies CMS inventories with Bouncy Castle. The first inventory enrolls the RSA and ML-DSA keys together, with the same trust on first use as today, and sets the "hybrid seen" flag at once: the node is never accepted in RSA only. Without the option, inventories stay in `rudder-signature-v1` until they move to CMS by default.
6. **RSA removal**, or hybrid kept indefinitely, once 9.1 agents are out of support.

The ML-DSA key is never used for TLS, so transport and signing are separated for the post-quantum part. The agent RSA key stays shared between transport and signing (see Decisions).

## Post-quantum enforcement level

A webapp setting defines what the server requires from the whole fleet. Each level includes the previous one. Policies propagate it to Apache and relayd.

Known limitation: enforcement covers HTTPS only. The CFEngine protocol (port 5309) keeps OpenSSL 3.5's default negotiation, which offers the hybrid group first but does not require it. Users who need a guarantee on every flow switch to HTTPS-only mode (`rudder.server.certificate.httpsOnly`).

| Level | Requires | Version |
| --- | --- | --- |
| None | Nothing: hybrid preferred, classical fallback accepted | 10.0 |
| Key exchange | Hybrid groups only (SecP384r1MLKEM1024 or X25519MLKEM768), on every HTTPS connection | 10.0 |
| Signatures | Key exchange + hybrid RSA + ML-DSA-87 signatures on reports and shared files, for every node | 10.1 |
| Authentication | Signatures + hybrid TLS authentication | Later |

Whatever the level, a node that has already sent a valid hybrid signature must keep signing in hybrid mode: node-by-node enforcement stays active below the Signatures level.

Before raising the level, the webapp shows the nodes that would be blocked: negotiated TLS group, missing ML-DSA key. A 9.1 agent is cut off at the Key exchange level if it ships an OpenSSL older than 3.5, and at the Signatures level in every case.

## Phase 4: policy signing (10.2)

The root server signs the policies it generates, in hybrid RSA-4096 + ML-DSA-87 CMS, and the agent verifies them before applying. Today, policies are protected only by the transport: pinned key with CFEngine, SPKI hash with HTTPS.

**What it brings**

- A compromised relay can no longer serve modified policies: it goes back to being a plain transport hop.
- Authenticity no longer depends on the channel, so neither on the transport mode nor on the user's PKI.

**Design**

- One signed manifest per node rather than one signature per file: SHA-512 hashes of every policy file, node UUID, and a monotonic generation counter.
- Rollback protection: the agent rejects a manifest whose counter is lower than the last one applied. A counter, not a date, so clock skew cannot be abused. This is the weakness already noted for plugins, whose signature does not cover the version.
- No fallback: once the agent holds the verification key, it rejects any unsigned policy. Otherwise an attacker only has to strip the signature.
- Signed with the root's agent keys: its RSA key and its ML-DSA-87 key from phase 2. The RSA key is also used for Apache TLS, but a hybrid signature requires both keys, and the ML-DSA key is never used for anything but signing. Root key rotation is not documented today, and it becomes a prerequisite here.
- Key distribution: existing nodes receive the verification key through a policy update, authenticated by the current transport pinning. New nodes get it at bootstrap, with the same trust on first use as current pinning; `rudder agent policy-server -t` can seed it. A reinstalled agent loses its key and counter and goes back to bootstrap trust.

## Phases 5 and 6: release key and TLS authentication

Both workstreams wait for the tooling to mature.

- **Phase 5, release key.** Packages and plugins are signed with an RSA-4096 OpenPGP key, verified by Sequoia or `gpgv`. Moving to post-quantum depends on ML-DSA support in OpenPGP and in these verifiers.
- **Phase 6, post-quantum TLS authentication.** ML-DSA certificates in TLS are still poorly supported. Authentication can only be broken in real time, unlike key exchange, so the risk of waiting is low.

## Decisions

**ML-DSA-87 rather than ML-DSA-65.**

- Margin: lattices are younger than RSA. Level 5 is the one that will hold the longest if cryptanalysis improves.
- Lifetime: agent keys live long and rotate rarely. Better to aim high from the start.
- Compliance: it is the level required by CNSA 2.0, and it covers European recommendations (ANSSI, BSI).
- Negligible cost: about 4.6 KB per signature and 2.6 KB of public key, on inventories and reports that are much larger. The fleet already signs with RSA-4096, which is much slower.

**RSA-4096 as the classical half of the hybrid.** 9.1 agents already understand it, and against a quantum computer, P-256 would fall before RSA-4096. Moving to elliptic curves would only bring compactness.

**CMS for signed files.** CMS supports multiple signers and optional embedded certificates. Reports omit certificates because relayd already has the node's pinned certificates. OpenSSL and Bouncy Castle support CMS natively. The price is ASN.1 complexity, hence the strict profile in phase 2.

**SLH-DSA set aside** for now: signatures of several tens of KB and slow signing. To reconsider if lattices become suspect.

**No timestamping authority.** Signatures are verified on receipt, with no archive to verify again later. The reference time is the time of verification.

**SecP384r1MLKEM1024 first, X25519MLKEM768 accepted.** ML-KEM-1024 is the CNSA 2.0 level and matches ANSSI's preference for the highest parameters; P-384 matches CNSA 1.0 for the classical half. Configure the HTTPS clients in the agents and relayd to offer the same group order as the server so the first key share matches and no HelloRetryRequest round trip is needed. Browsers on the web UI only offer X25519MLKEM768, which stays accepted. Cost: about 1.7 KB of key share in each direction per handshake, negligible for agents.

**Agent RSA key shared between transport and signing.** The cross-protocol risk stays low even though TLS 1.3 and CMS both use RSA-PSS: TLS 1.3 signs a block that starts with 64 spaces and a context string, while CMS always signs the DER-encoded signed attributes, which start with a SET tag. The two inputs cannot be confused, which is one reason signedAttrs are mandatory in the profile. Users who want separate keys move transport to their own PKI (HTTPS + CA mode). This mode will also be the natural path for post-quantum TLS authentication in phase 6.

## Risks and open questions

- [ ] Test mixed-version deployments so agents enable each new report format only after the root and any verifying relays can read it.
- [ ] Test that OpenSSL and RustCrypto accept and reject the same reports for both phase 2 profiles. Validate dual signatures and ML-DSA-87 on both backends and interoperability with Bouncy Castle.
- [ ] Choose the Windows signing backend and how to ship OpenSSL 3.5 for HTTPS. Run the library tests on Windows, including key migration and backup permissions.
- [ ] List the OpenSSL version shipped with 9.1 agents.
- [ ] Document root and relay key rotation, a prerequisite for phase 4.
- [ ] Choose the phase and version for moving all inventories to CMS and hybrid signatures by default.
- [ ] Decide how to migrate the few nodes still on RSA-2048 (Linux agents installed before 4.3, never rotated): rotate them to RSA-4096 before phase 3 through the node key rotation API, or accept RSA-2048 as the classical half of their hybrid signatures. To align with the planned minimum of 3072 bits in a future major release.
