#!/bin/sh
# After install or upgrade: the settings folder the service may write, the person who installed
# (they may change settings from the window without root), then start the service.
set -e
mkdir -p /etc/smart-routing
uid="${SUDO_UID:-${PKEXEC_UID:-}}"
if [ -n "$uid" ] && [ "$uid" != 0 ] && [ ! -s /etc/smart-routing/users ]; then
    echo "$uid" > /etc/smart-routing/users
    chmod 644 /etc/smart-routing/users
fi
for old in /usr/local/bin/sr /usr/local/bin/smart-routing-gui; do
    if [ -e "$old" ]; then
        echo "Smart Routing: an older copy is in $old and comes first on PATH; remove it with: sudo $old uninstall"
        break
    fi
done
if [ -d /run/systemd/system ]; then
    systemctl daemon-reload || true
    systemctl enable smart-routing.service || true
    # Restart, not start: an upgrade must replace the running daemon.
    systemctl restart smart-routing.service || true
else
    echo "Smart Routing: systemd is not running; start 'sr daemon' with your init system."
fi
