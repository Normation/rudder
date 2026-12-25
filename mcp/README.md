# Rudder MCP server

An [MCP](https://modelcontextprotocol.io) server that lets AI assistants query a Rudder server.
It runs on the Rudder server, behind its Apache, at `https://<server>/rudder/mcp`.

It only reads: nothing it provides changes Rudder.

## What it provides

Tools, called by the model:

| Tool | What it gives |
|---|---|
| `get_current_account` | The API account behind the token and its rights: checks that the connection works |
| `get_server_info` | Rudder version, relays, OS, node counts, plugins, webapp status, global compliance |
| `list_nodes` | The accepted nodes, all or those matching a Rudder node search |
| `get_node` | A node's configuration and inventory, including software and available updates |
| `get_node_compliance` | A node's compliance, detailing what is not compliant, with the agent's messages |
| `get_node_policies` | A node's rules, directives (with their parameters), groups and properties |
| `get_technique` | A technique, with its YAML definition for editor techniques |

Prompts, picked by the user in their client:

| Prompt | What it does |
|---|---|
| `audit_policies` | Audits a node's policies for conflicts and inconsistencies, or a technique against Rudder's best practices |

The tools are not a stable interface and will change between versions: scripts should use the
Rudder API.

## Use

**1. Get an API token.** In Rudder, *Administration > API accounts*, create an account for the
MCP client and copy its token. Use a dedicated read-only (`ro`) account per client.
With the api-authorization plugin, you can limit an `acl` account to the endpoints the
client needs, or use a user token with the corresponding read rights. See the
[rights each tool needs](DESIGN.md#rudder-rights).

The token is the only credential: each tool call is checked with Rudder and runs with that
account's rights, the MCP server adds none of its own. Rudder's system token is refused.

**2. Add the server to your MCP client**, as a Streamable HTTP server at
`https://<server>/rudder/mcp`, with the token sent as `Authorization: Bearer <token>`. For
example, with Claude Code:

```sh
claude mcp add --transport http rudder https://<server>/rudder/mcp \
  --header "Authorization: Bearer <token>"
```

or in the JSON configuration most clients use:

```json
{
  "mcpServers": {
    "rudder": {
      "type": "http",
      "url": "https://<server>/rudder/mcp",
      "headers": { "Authorization": "Bearer <token>" }
    }
  }
}
```

The client must trust the Rudder server's certificate.

**3. Check it**: ask the assistant which Rudder account it uses (`get_current_account`). A
missing or rejected token is reported with the reason.

## Install

On the Rudder server, as root, from the extracted archive:

```sh
./INSTALL.sh
```

It installs:

| File | To |
|---|---|
| `rudder-mcp` | `/opt/rudder/bin/` |
| `main.conf`, `logging.conf` | `/opt/rudder/etc/rudder-mcp/` (kept if they already exist) |
| `rudder-mcp.service` | `/etc/systemd/system/` |
| `10-rudder-mcp-loopback.conf` | `/etc/systemd/system/rudder-mcp.service.d/` for a new default configuration or an install with `--loopback-only` |
| `rudder-apache-mcp.conf` | `/opt/rudder/etc/`, included by the Rudder webapp Apache configuration |

adds an `IncludeOptional` of `rudder-apache-mcp.conf` to
`/opt/rudder/etc/rudder-apache-webapp-ssl.conf` if missing, then enables and restarts the
`rudder-mcp` service, and reloads Apache. Running it again upgrades.

When the installer creates `main.conf`, it enables the loopback-only IP filter. Upgrades
keep the existing network policy. To enable the filter on an existing installation with
local Apache and a local Rudder API, run `./INSTALL.sh --loopback-only`.

On RPM-based systems, upgrading `rudder-server` replaces `rudder-apache-webapp-ssl.conf` and drops
the include: run `INSTALL.sh` again afterwards.

## Uninstall

On the Rudder server, as root, from the extracted archive:

```sh
./UNINSTALL.sh
```

It removes the files above, stops and disables the service, and reloads Apache. The
configuration in `/opt/rudder/etc/rudder-mcp/` and the loopback drop-in are kept, unless
called with `--purge`.

## Configure

Settings are in `/opt/rudder/etc/rudder-mcp/main.conf` and `logging.conf`, all optional; the
defaults are shown in the files. Restart the service after a change:

```sh
systemctl restart rudder-mcp
```

Logs are in the journal: `journalctl -u rudder-mcp`.

The loopback drop-in allows incoming and outgoing IP traffic on loopback addresses, on
any port. Enforcement requires kernel and systemd support for cgroup BPF. For a remote
HTTPS API or reverse proxy, use `systemctl edit rudder-mcp.service` to allow the peer's
IP address alongside loopback, then restart the service. An override for a single IPv4
peer looks like this.

```ini
[Service]
IPAddressAllow=192.0.2.10/32
```

Allow each address the peer can use, including IPv6 where applicable. If the service
uses a DNS resolver over IP, its address must also be allowed.

`VERSION` gives the version and the commit the archive was built from.
