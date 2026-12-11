#!/bin/sh

# Uninstall the Rudder MCP server from a Rudder server, undoing INSTALL.sh
# The configuration is kept, unless called with --purge

set -e

case "$1" in
  "") purge=false ;;
  --purge) purge=true ;;
  *) echo "Usage: $0 [--purge]" >&2; exit 1 ;;
esac

# Unload rudder-apache-mcp.conf first: no route to a stopped service. Its include in
# rudder-apache-webapp-ssl.conf is optional, and is kept
echo "Removing /opt/rudder/etc/rudder-apache-mcp.conf"
rm -f /opt/rudder/etc/rudder-apache-mcp.conf
if [ -d /etc/apache2 ]; then
  apache=apache2
else
  apache=httpd
fi
echo "Reloading ${apache}"
systemctl reload "${apache}"

# Also succeeds when the service is already gone
echo "Stopping and disabling the rudder-mcp service"
systemctl disable --now rudder-mcp 2>/dev/null || true
echo "Removing /etc/systemd/system/rudder-mcp.service"
rm -f /etc/systemd/system/rudder-mcp.service
if [ "${purge}" = true ]; then
  rm -f /etc/systemd/system/rudder-mcp.service.d/10-rudder-mcp-loopback.conf
fi
systemctl daemon-reload
systemctl reset-failed rudder-mcp 2>/dev/null || true

echo "Removing /opt/rudder/bin/rudder-mcp"
rm -f /opt/rudder/bin/rudder-mcp

if [ "${purge}" = true ]; then
  echo "Removing the configuration in /opt/rudder/etc/rudder-mcp"
  rm -rf /opt/rudder/etc/rudder-mcp
else
  echo "Keeping the configuration in /opt/rudder/etc/rudder-mcp (remove it with --purge)"
fi

echo "Rudder MCP server uninstalled"
