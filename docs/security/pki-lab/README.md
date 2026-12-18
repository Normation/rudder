# Custom PKI for dev/test

A test PKI for Rudder's HTTPS + CA mode (`cert_validation`, see
[cryptography.md](../cryptography.md#https--ca-cert_validation)): a root CA, an intermediate
CA and leaf certificates with the strictest key usages the product allows.

* `pki` creates the CA, then the certificates of one node per run, all in `target/`,
  which git ignores.
* `ca.conf` holds the whole configuration of the certificates: `pki` makes each of them
  with one `openssl req -x509` that reads it, so the system `openssl.cnf` adds nothing to
  them.
* `install.sh` installs a node's certificates and switches the node to HTTPS + CA.
* `example.sh` generates a sample lab: a root server, a relay and agents with each key type.
  It then checks the certificates, see [Checks](#checks).

`pki` needs Python 3.9 or later and OpenSSL 3.0 or later, and nothing else.

## Transport only

The lab's certificates only authenticate HTTPS connections between agents, relays and
the root server. On the root server, the web interface and the API share Apache's virtual
host, so browsers get the lab certificate too.

They are not linked to a node's internal credentials, which `rudder agent check` keeps
generating and managing as usual: the agent key pair (`ppkeys/localhost.priv`), its
self-signed `agent.cert`, and the key that Rudder stores for an accepted node. These still
sign inventories and run reports, and Rudder verifies those signatures with the stored
key, whatever certificate the node used over HTTPS. `agent-http.key` is a separate key.
The only link between the two is the node id, which `agent-http.cert` carries in its
`UID`, and which Apache matches against `/policies/<id>/`.

So issuing, replacing or revoking a lab certificate does not change a node's identity or
its stored key, and rotating or resetting a node's key does not touch its lab
certificates.

## Generate

Generate the CA, then every node's certificates, on a single machine:

```bash
./pki ca --key-type p384
./pki node --id root --hostname server --key-type p384
./pki node --id de7a81f9-8e68-4f6c-8cc4-cde8bb40c016 --hostname agent1 --type agent --key-type p256
./pki node --id 0056ca60-fc82-4cd6-be9b-ee07f8d79693 --hostname relay --type mixed --key-type ed25519
```

| Command | Option | Value |
|---|---|---|
| `ca` | `-k`, `--key-type` | Key type of both CAs: `rsa:<bits>`, `p256`, `p384`, `p521`, `ed25519` or `ed448`. Default: `p384` |
| | `--identity` | Where node certificates carry the node id: `san` (default) or `uid`, see below |
| `node` | `-i`, `--id` | Node id: its UUID, or `root` for the root server. Required |
| | `-n`, `--hostname` | The name other nodes use to reach this node (see below). Required |
| | `-t`, `--type` | `agent`, `mixed` or `split` (default), see below |
| | `-k`, `--key-type` | Node key, same values as for the CA. Default: `rsa:2048` |
| `clean` | | Remove `target/`: the CA and all certificates |
| all | `-v`, `--verbose` | Print the `openssl` commands |

`pki <command> --help` describes each command.

### Node certificates

Each `node` run writes `target/certs/<hostname>/`: the node's keys and certificates, the root CA
certificate and `install.sh`, but no CA private key. A later run for the same hostname
replaces them.

The type sets which certificates a node gets. The agent is identified by its node id (see
[Node id](#node-id)), Apache by the hostname in the `subjectAltName`. In HTTPS + CA mode,
Apache uses `server.cert` when it exists, and `agent-http.cert` otherwise.

| `--type` | Files | For |
|---|---|---|
| `agent` | `agent-http.{key,cert}`: `clientAuth`, node id | Agents |
| `mixed` | `agent-http.{key,cert}`: `serverAuth` and `clientAuth`, node id, SAN `DNS:<hostname>` | Policy servers: one certificate for both roles |
| `split` | `agent-http.{key,cert}` as for `agent`, plus `server.{key,cert}`: `serverAuth`, `CN` and SAN `DNS:<hostname>` | Policy servers: one certificate each, `server.cert` also serving the web interface on the root server |

Agents and relayd check that the server's certificate matches the name they connect to, so
`--hostname` must be the policy server name configured on the nodes below it.

### Node id

The policy server's Apache matches the node id in a node's certificate against the
requested `/policies/<id>/`. `pki ca --identity` sets where the lab's certificates carry
it, for every node, so that agents and policy servers always agree:

* `san` (default): in the first DNS entry of the `subjectAltName`, `<id>.nodes.rudder.test`,
  with `CN=<hostname>` as subject. This is what a PKI is most likely to issue, as names in
  the subject are deprecated in favor of the SAN. `.test` is reserved, so no public CA
  issues certificates for this domain. Apache needs a `rudder-apache-nodes-auth.conf` to
  read the id there: `pki node` writes one in the folders of the nodes that serve HTTPS
  (`split` and `mixed` types), and `install.sh` installs it.
* `uid`: in the subject, `UID=<id>`. This is what Apache reads without extra
  configuration.

The user documentation describes this file (*Node-server trust and certificates*, *Node ID
in the Subject Alternative Name*). A policy server refuses a node whose certificate carries
another id, or none where it looks, with `404 Not Found`.

### The CA

All nodes share one CA, which `pki ca` creates in `target/ca/`. It refuses to replace an
existing CA, as that would invalidate every certificate already installed: `pki clean`
removes `target/`, with the CA and all certificates, first. `pki node` fails until there
is a CA.

Both CA keys have the type given to `pki ca`, independent of the nodes' key types, so
that each node can test a different key type under the same chain. Its signatures use a
digest sized to it: SHA-256 for RSA and P-256, SHA-384 for P-384, SHA-512 for P-521, none
for EdDSA. The CA records its key type and the node identity in `target/ca/key_type` and
`target/ca/identity`, for later `pki node` runs.

Only the root CA is a trust anchor: every node trusts `rootca.crt` alone. Each `.cert`
file holds the leaf certificate followed by the intermediate CA, so that peers can build
the chain from what is sent during the TLS handshake, as with a real PKI. `pki` checks
each leaf against the root with `openssl verify -x509_strict`, for the purposes it is made
for.

Generating on a node needs the CA private keys there. When the nodes do not share the lab
folder, read a node's identity on it, and pass it to `pki node` on the generating machine:

```bash
cat /opt/rudder/etc/uuid.hive; hostname --fqdn
```

### Checks

After generating its lab, `example.sh` verifies each certificate as its peers do: with
`openssl verify -x509_strict`, from the `.cert` file as sent during the TLS handshake (the
leaf, then the intermediate), trusting the root CA only. It exits with an error when a
check fails. It checks that:

* each certificate is valid for its purposes: client authentication for every agent
  certificate, server authentication for `server.cert` and for `mixed` certificates;
* server certificates are valid for their hostname, as agents check it, and not for
  another one;
* each agent certificate carries its node id where the lab puts it, the way the policy
  server's Apache reads it (first DNS entry of the SAN, or subject `UID`).

It also checks that verification fails, as it must, for:

* a certificate used for a purpose it does not have: an `agent` certificate as a server,
  a `server.cert` as a client;
* another node's id;
* the leaf without the intermediate;
* a chain checked against another CA;
* a date before or after the validity period.

These checks cover the certificates only. They do not check a running server: for that,
see the troubleshooting commands of the user documentation.

## Install

Copy `target/certs/<hostname>/` to the node, and run its `install.sh` there as root. Install the
root server first: the other nodes need it in HTTPS + CA mode.

`install.sh`:

* copies `agent-http.{key,cert}`, and `server.{key,cert}` if present, to
  `/opt/rudder/etc/ssl/`;
* copies `rudder-apache-nodes-auth.conf` to `/opt/rudder/etc/` if present, and otherwise
  removes the one installed by an earlier lab, then reloads Apache if it is installed. The
  agent only reloads Apache when the node switches to HTTPS + CA, not when it already uses
  it;
* sets `https_only` and `cert_validation` in `/opt/rudder/etc/agent.conf`;
* on the root server: copies `rootca.crt` to `/opt/rudder/etc/ssl/ca.crt`, writes the
  `rudder.server.certificate.*` properties to
  `/opt/rudder/etc/rudder-web.properties.d/10-https-ca.properties`, restarts Jetty and
  waits until the policies enable certificate validation. From then on, the policies
  deploy the CA to every node;
* on other nodes: copies `rootca.crt` to `/var/rudder/lib/ssl/policy_server_ca.pem`, then
  resets the agent, so that the reset's policy download already validates the server;
* runs the agent.

There is no uninstall script. Going back to pinning is more than deleting these files: the
agent writes `https_only` and `cert_validation` back to `agent.conf` as long as its current
policies enable them. Reinstalling a lab node is simpler.

### Shared lab folder

When every node sees the whole lab folder, for example a folder shared with all the VMs,
there is nothing to copy. Generate the certificates once, from any machine, then run
`install.sh` from the lab folder on each node, the root server first:

```bash
./example.sh                                 # once, from any machine
sudo ./target/certs/<hostname>/install.sh    # on each node
```

`<hostname>` is the `--hostname` given to `pki node`: `server`, `relay`, `agent1`… with
`example.sh`.

To generate a node's certificates from its own identity instead, run `pki ca` once, then
on each node:

```bash
host="$(hostname --fqdn)"
./pki node --id "$(cat /opt/rudder/etc/uuid.hive)" --hostname "${host}" --type agent
sudo ./target/certs/"${host}"/install.sh
```

On the root server and relays, use `--type split` or `--type mixed`: Apache needs a server
certificate, and `agent` only gives a client one. Their hostname must be the name the
nodes below them use to reach them. Every node then needs Python and OpenSSL,
and can read the CA private keys: only do this in a throwaway lab.
