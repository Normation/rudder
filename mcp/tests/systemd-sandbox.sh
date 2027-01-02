#!/bin/sh
# Run as root on a disposable systemd VM after installing the default package.
# Use a world-readable fixture at /var/rudder/sandbox-probe and serve the same
# fixture over HTTP at /sandbox-probe on 127.0.0.1:8080 and 192.0.2.1:8080.

set -eu

probe=/var/rudder/sandbox-probe
local_url=http://127.0.0.1:8080/sandbox-probe
remote_url=http://192.0.2.1:8080/sandbox-probe

fetch() {
  curl --noproxy '*' --silent --max-time 3 --output /dev/null "$1"
}

if [ "${1-}" = --confined ]; then
  fetch "$local_url"
  if [ -r "$probe" ]; then
    echo "The service could read $probe" >&2
    exit 1
  fi
  if fetch "$remote_url"; then
    echo "The service could reach $remote_url" >&2
    exit 1
  fi
  exit 0
fi

# Establish that both addresses and the file are accessible before applying the unit policy.
setpriv --reuid=65534 --regid=65534 --clear-groups cat "$probe" > /dev/null
fetch "$local_url"
fetch "$remote_url"

# Run the probe under the installed unit and its drop-ins in a separate oneshot service.
unit=$(mktemp --suffix=.service /run/systemd/system/rudder-mcp-sandbox-test-XXXXXX)
cleanup() {
  rm -f "$unit" "$unit.sh"
  systemctl daemon-reload
}
trap cleanup EXIT
install -m 755 "$0" "$unit.sh"
systemctl cat rudder-mcp.service > "$unit"
chmod 644 "$unit"
cat >> "$unit" <<EOF

[Service]
Type=oneshot
Restart=no
ExecStart=
ExecStart=/bin/sh $unit.sh --confined
EOF
systemctl daemon-reload
systemctl start "${unit##*/}"
