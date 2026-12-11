#!/bin/sh

# Install or upgrade the Rudder MCP server on a Rudder server, from the extracted archive

set -e

cd "$(dirname "$0")"

case "$#:${1-}" in
  0:) loopback=false ;;
  1:--loopback-only) loopback=true ;;
  *) echo "Usage: $0 [--loopback-only]" >&2; exit 1 ;;
esac

echo "Installing /opt/rudder/bin/rudder-mcp"
install -m 755 rudder-mcp /opt/rudder/bin/rudder-mcp
# A new main.conf uses local Apache and API endpoints. Existing installations may use remote ones.
if [ "${loopback}" = true ] || [ ! -e /opt/rudder/etc/rudder-mcp/main.conf ]; then
  echo "Installing the loopback-only systemd drop-in"
  install -D -m 644 10-rudder-mcp-loopback.conf /etc/systemd/system/rudder-mcp.service.d/10-rudder-mcp-loopback.conf
fi
# Keep the configuration on upgrade. World-readable whatever the umask: the service runs as a
# throwaway user (DynamicUser)
install -d -m 755 /opt/rudder/etc/rudder-mcp
for conf in main.conf logging.conf; do
  if [ -f "/opt/rudder/etc/rudder-mcp/${conf}" ]; then
    echo "Keeping existing /opt/rudder/etc/rudder-mcp/${conf}"
  else
    echo "Installing default /opt/rudder/etc/rudder-mcp/${conf}"
    install -m 644 "${conf}" "/opt/rudder/etc/rudder-mcp/${conf}"
  fi
done
# Installed by hand, not by a package: under /etc
echo "Installing /etc/systemd/system/rudder-mcp.service"
install -m 644 rudder-mcp.service /etc/systemd/system/rudder-mcp.service
echo "Installing /opt/rudder/etc/rudder-apache-mcp.conf"
install -m 644 rudder-apache-mcp.conf /opt/rudder/etc/rudder-apache-mcp.conf

# Include it in the webapp configuration, before the ProxyPass for all of /rudder: the first
# matching ProxyPass wins. Optional, so that UNINSTALL.sh only has to remove the file
webapp_conf=/opt/rudder/etc/rudder-apache-webapp-ssl.conf
if grep -q '^[[:space:]]*IncludeOptional[[:space:]]\+/opt/rudder/etc/rudder-apache-mcp\.conf' "${webapp_conf}"; then
  echo "${webapp_conf} already includes rudder-apache-mcp.conf"
else
  if ! grep -q '^[[:space:]]*ProxyPass[[:space:]]\+"/rudder"[[:space:]]' "${webapp_conf}"; then
    echo "No ProxyPass for /rudder in ${webapp_conf}, add before it by hand:" >&2
    echo "IncludeOptional /opt/rudder/etc/rudder-apache-mcp.conf" >&2
    exit 1
  fi
  echo "Adding the include of rudder-apache-mcp.conf to ${webapp_conf}"
  sed -i '0,/^[[:space:]]*ProxyPass[[:space:]]\+"\/rudder"[[:space:]]/s//# Rudder MCP server, when installed\nIncludeOptional \/opt\/rudder\/etc\/rudder-apache-mcp.conf\n\n&/' "${webapp_conf}"
fi

echo "Enabling and restarting the rudder-mcp service"
systemctl daemon-reload
systemctl enable rudder-mcp
systemctl restart rudder-mcp

# Load rudder-apache-mcp.conf
if [ -d /etc/apache2 ]; then
  apache=apache2
else
  apache=httpd
fi
echo "Reloading ${apache}"
systemctl reload "${apache}"

echo "Rudder MCP server installed, at https://<server>/rudder/mcp"
