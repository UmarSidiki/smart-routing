#!/bin/sh
# smart-multipath.sh
#
# Kept so older hooks and the tun2socks service keep working. The real work is
# done by `smart-routing apply`, so there is only one copy of the routing rules.
#
# It never fails the caller: a routing problem must not stop the phone service
# from starting. Problems go to the system journal (tag smart-multipath).
if [ -x /usr/local/bin/smart-routing ]; then
    /usr/local/bin/smart-routing apply >/dev/null 2>&1 \
        || logger -t smart-multipath "smart-routing apply did not finish; see: smart-routing apply"
else
    logger -t smart-multipath "smart-routing is not installed; run Setup again"
fi
exit 0
