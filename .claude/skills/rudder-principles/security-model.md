# Rudder security model and assumptions

This is the reference for what Rudder protects, against whom, and which design choices
are deliberate. Read it before any security-relevant design, change or review, in any
language. The language skills hold the mechanics; this file holds the model they apply.

Sources of truth, which win over any summary here:

- [`docs/security/cryptography.md`](../../../docs/security/cryptography.md): every
  primitive, key, trust anchor and protected flow, with the property each flow claims.
- [`SECURITY.md`](../../../SECURITY.md): disclosure policy.

## 1. What we protect, in order

1. **Confidentiality of secrets.** Protect passwords, tokens, private keys and other
   secrets wherever they appear, including in policies, inventories, reports and shared files.
2. **Integrity of the managed systems.** The agent runs as root (or SYSTEM) on every
   node and does what the server tells it.
3. **Integrity of the server's view**: inventories, compliance reports, node identity.
   Wrong data leads operators and policies to wrong decisions.
4. **Confidentiality of other data** in inventories, reports, policies and shared files.
5. **Availability** comes last. Refusing to act, aborting a run or rejecting input is
   acceptable. Fail closed.

## 2. Principals and trust levels

From most to least trusted. A finding is a lower-trust principal gaining a capability
of a higher-trust one.

| Principal | Trusted for | Not trusted for |
|---|---|---|
| Root server and the webapp system user | Everything. Before 9.2 the webapp runs as root. From 9.2 it runs as `rudder-webapp`, which is root-equivalent on the server by design (owns `hooks.d`, sudo on hooks and `rudder package`, writes `/etc/systemd/system` and `/etc/cron.d`) | n/a: webapp → root on the server is not a finding |
| Rudder administrator (unrestricted user) | Everything the UI/API offers, including running code on all nodes | n/a |
| Tenant-restricted user or API account | Objects of their tenants only | Anything outside their tenants. A cross-tenant read or write is a vulnerability |
| API token | Exactly its account's rights (ACL or owner's rights) | More than that. A service acting for a token (MCP server, plugins) must never add rights |
| Relay | Forwarding for its subtree, plus everything an accepted node is trusted for | Nodes outside its subtree. A compromised relay is assumed to compromise its subtree, not the root |
| Accepted node | Its own identity: its inventory, its reports, the files it shares | Any other node's identity, data or policies |
| Pending node | Proof of possession of the key it presents | Its claimed identity, until a human (or an auto-accept rule) accepts it |
| Local unprivileged user on a node or server | Nothing | Influencing anything root does: paths, symlinks, races, environment |
| Network attacker | Nothing. Assumed active (read, drop, replay, inject) | |
| Plugin and package repositories | Only what carries a valid Rudder signature. The unsigned plugin index and license archive rely on HTTPS only | Anything unsigned or with a mismatching hash. Not protected: a downgrade to an older signed plugin (`cryptography.md`, *Packages and plugins*) |

## 3. Identity and trust establishment

- **A node is a UUID bound to an RSA key.** The binding is the `UID` in the agent
  certificate subject (HTTPS, S/MIME) and the key stored in the inventory once accepted
  (`CertifiedKey`).
- **Trust is first established without prior authentication (TOFU)** at a few known
  points, and nowhere else:
  - agent bootstrap pins the policy server key (CFEngine `trustkey`);
  - the HTTPS calls before `POLICY_SERVER_KEY_HASH` is known, which arrives only with
    the first policies generated after acceptance. In HTTPS-only mode and on Windows,
    this includes the policies downloaded before acceptance, which are executed code,
    unless the pin is given at installation (`policy-server -t`, Linux only);
  - the first inventory of a new node. For an accepted node, resetting the key
    authorizes the next valid inventory to establish its replacement. The node stays accepted;
  - `trustkeysfrom` on root and relays, permanently open to the allowed networks.
  Node acceptance is the human trust decision. The proof of possession in a first
  inventory does not replace it: acceptance and certification are separate decisions
  (`cryptography.md`, *Node key lifecycle*, which lists every allowed state change of a
  node key). Registering a node key through the
  API (node creation, or node update with `agentKey`) is also a trust decision, made by
  the API caller: it pre-provisions nodes and rotates keys without trust on first use
  (`cryptography.md`, *Inventory signature*). `Node.Write` is enough to set a node's
  key, by design. Never add a new TOFU point
  silently, and never make an existing one wider.
- **Two transport modes**, chosen by configuration, never downgraded silently:
  certificate pinning (default) and the user's PKI ("HTTPS + CA"). Under pinning,
  hostname checks are irrelevant and chain building is disabled on purpose.

## 4. Deliberate design decisions: not bugs

Do not "fix" these, and do not report them as findings. Challenge them only as an
explicit design discussion.

- WebDAV `htpasswd-webdav-initial` is the public constant `rudder:rudder`, and
  `htpasswd-webdav` is a password shared by every node. They are not node
  authentication: signatures on inventories and reports are.
- `danger_accept_invalid_hostnames(true)` and `NOINTERN | NOVERIFY` in relayd under
  pinning.
- The agent private key has no passphrase. It is protected by file permissions
  (`ppkeys` is `700`, keys are `600`). On Windows it is encrypted with a constant
  passphrase, which protects nothing: only file permissions can protect it.
- CFEngine identifies keys by MD5 digest (`ppkeys/root-MD5=…`). It is inherited, not
  to be copied anywhere else.
- TOTP (since 9.2) uses HMAC-SHA1, as RFC 6238 and authenticator apps expect.
- A user or API token with `Node.Write` can set a node's key (`agentKey`), which
  replaces the node's identity: managing node keys is part of managing nodes.
- Rudder skips TOTP for OIDC and OAuth2 users. Operators who require MFA for these
  users must enforce it at the identity provider.
- Agent certificates are self-signed and valid 10 years; validity is not checked under
  pinning.
- The Web/API vhost uses the root server's agent certificate by default. Operators can
  split the vhost and install a CA-issued certificate.
- Denial of service is a low priority (see §1), except when it hides compromise or
  stops security updates.

## 5. Cryptography rules (all languages)

- **`docs/security/cryptography.md` is updated in the same change** as any addition,
  removal or change of a primitive, key, signed format, trust anchor or protected flow.
- **No new primitive, format or protocol** without a design discussion. Reuse the
  existing ones. Accept algorithms from an allowlist, rejected at parse time, never
  defaulted.
- **A signature authenticates exactly the bytes it covers.** Everything the verifier
  relies on (target, identifier, path, expiry, algorithm, node id) must be inside the
  signed data, or come from the verifier's own trusted state. A message signed for one
  node or one purpose must be refused for another.
- **A signature gives no freshness.** Without a challenge from the receiver, any signed
  message can be replayed. Identify the state used to detect duplicates and how long
  it is retained. For example, relayd checks for a run log's first report in retained history.
- **Verify, then use only what was verified.** Store and forward the verified bytes, or
  a re-encoding of the parsed value (certificates: write PEM from the parsed DER),
  never the raw input next to a successful check.
- **One grammar per format.** When two parsers read the same bytes (OpenSSL,
  BouncyCastle, Rust `openssl`, a shell `sed`), any disagreement is an authentication
  bypass. PR 7631 was bypassed that way: BouncyCastle counted one certificate in a PEM
  bundle where OpenSSL loaded two.
- **Authenticate positively**: reach "verified" only through an explicit success
  value, ideally a type that only the check can build. Never infer success from the
  absence of an error.
- **Hash by secret entropy**: Argon2id (bcrypt for legacy hashes) for human-chosen
  secrets; SHA-512 for high-entropy random secrets such as API tokens. Compare secrets in
  constant time. Generate secrets from an OS CSPRNG only.
- **TLS 1.3**: servers (Apache, `cf-serverd`) only offer 1.3. Rust clients built on
  reqwest with native-tls can only set a 1.3 floor from reqwest 0.13.4; older branches
  set 1.2 and rely on the server.

## 6. Authorization: close the sibling paths

The most frequent security defect shape in Rudder is a control applied on one path
and bypassed by a sibling path: a tenant or authz check in the API but not in an
import, a rollback, a cache filled with a system context, a raw LDAP read or a
deprecated reader. When you add or change a control:

- enforce it at the lowest layer that sees every path (repository, query), not only at
  the endpoint;
- list the other paths that reach the same data or action, and check each one;
- use the system context only for maintenance writes, never to serve data back to a
  user.

## 7. Triage: is it a vulnerability?

- **Yes** when a lower-trust principal of §2 crosses to a higher one, or when a claim in
  `cryptography.md` does not hold.
- **Yes**, even through unchanged code, when a control introduced in a release is
  routed around by a sibling path. Rate it against what the previous release offered.
- **Hardening, not a vulnerability**: same behaviour and boundary as before, with no
  control involved; anything §4 lists; webapp → root on the server.
- Use [§1](#1-what-we-protect-in-order) as the default priority. Assess each finding
  by the privileges, systems and secrets it could put at risk.
