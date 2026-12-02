#!/bin/sh
# After removal: let systemd forget the unit. Settings stay in /etc/smart-routing.
if [ -d /run/systemd/system ]; then
    systemctl daemon-reload || true
fi
