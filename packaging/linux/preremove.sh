#!/bin/sh
# Before removal (not upgrade): stop the service, which puts the routes back.
# deb passes "upgrade" and rpm passes 1 on upgrade; Arch calls this only on removal.
case "$1" in
    upgrade | 1) exit 0 ;;
esac
if [ -d /run/systemd/system ]; then
    systemctl disable --now smart-routing.service || true
fi
