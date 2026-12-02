#!/usr/bin/env bash
# Kernel tests in private namespaces: route mode and VPN mode end to end, over two fake uplinks
# and a local web server that stands in for the internet. Nothing here touches this machine's
# routes, config, journal or service: everything runs in a new user, network and mount namespace
# that disappears when the script ends.
#
#   ./scripts/test-netns.sh           checks (route mode, VPN mode, phone proxy, app rule, crash)
#   ./scripts/test-netns.sh bench     also measures VPN mode against direct downloads
#
# Needs ip, tc, unshare, nsenter, curl, python3 and socat, and unprivileged user namespaces.
# /etc/smart-routing and /var/lib/smart-routing must exist (they are hidden behind temporary
# folders here); on a fresh machine create them once with `sudo mkdir -p`.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [[ "${1:-}" != "--inside" ]]; then
    profile="${SR_PROFILE:-release}"
    flag=(); [[ "$profile" == release ]] && flag=(--release)
    cargo build -q "${flag[@]}" --manifest-path "$ROOT/rust/Cargo.toml" -p sr-cli --bin sr
    export SR="$ROOT/rust/target/$profile/sr"
    # A PID namespace too: when this script ends, every process it started ends with it.
    exec unshare --user --map-root-user --net --mount --pid --fork --mount-proc --kill-child \
        -- "$0" --inside "$@"
fi
shift
MODE="${1:-check}"

WORK="$(mktemp -d)"
PIDS=()
cleanup() {
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done
    rm -rf "$WORK"
}
trap cleanup EXIT

pass=0
fail=0
ok() { echo "  ok    $*"; pass=$((pass + 1)); }
bad() { echo "  FAIL  $*"; fail=$((fail + 1)); }
check() { local what="$1"; shift; if "$@"; then ok "$what"; else bad "$what"; fi; }

# --- private copies of the service's folders -------------------------------------------------
mount -t tmpfs tmpfs /run
mkdir -p /run/smart-routing
# A fresh sysfs shows this namespace's adapters (the service reads indexes and counters there).
mount -t sysfs sysfs /sys
for d in /etc/smart-routing /var/lib/smart-routing; do
    if [[ ! -d "$d" ]]; then
        echo "$d is missing; create it once with: sudo mkdir -p $d" >&2
        exit 2
    fi
    mkdir -p "$WORK$d"
    mount --bind "$WORK$d" "$d"
done

# --- the "internet": a second namespace with two uplinks, a web server and probe targets -----
unshare --net --fork --kill-child sleep 3600 &
NET=$!
PIDS+=("$NET")
sleep 0.3
R() { nsenter --net="/proc/$NET/ns/net" -- "$@"; }

ip link set lo up
ip link add eth1 type veth peer name upA netns "$NET"
ip link add eth2 type veth peer name upB netns "$NET"
ip addr add 10.1.0.2/24 dev eth1
ip addr add 10.2.0.2/24 dev eth2
ip link set eth1 up
ip link set eth2 up
ip route add default via 10.1.0.1 dev eth1 metric 100
ip route add default via 10.2.0.1 dev eth2 metric 200

R ip link set lo up
R ip addr add 10.1.0.1/24 dev upA
R ip addr add 10.2.0.1/24 dev upB
R ip link set upA up
R ip link set upB up
R ip link add net0 type dummy
R ip link set net0 up
for a in 203.0.113.10 1.1.1.1 8.8.8.8; do R ip addr add "$a/32" dev net0; done

mkdir -p "$WORK/www"
head -c $((24 << 20)) /dev/zero >"$WORK/www/big.bin"
head -c $((6 << 20)) /dev/zero >"$WORK/www/mid.bin"
R python3 -m http.server 8080 --bind 203.0.113.10 --directory "$WORK/www" >/dev/null 2>&1 &
PIDS+=($!)
# The service checks each link with a TCP connect to 1.1.1.1:443 and 8.8.8.8:443.
R socat TCP-LISTEN:443,fork,reuseaddr SYSTEM:true >/dev/null 2>&1 &
PIDS+=($!)
sleep 0.5

UPLINKS=(upA upB)
shape() { # rate per uplink in the download direction, e.g. 40mbit; "off" removes it
    for dev in "${UPLINKS[@]}"; do
        R tc qdisc del dev "$dev" root 2>/dev/null || true
        [[ "$1" == off ]] || R tc qdisc add dev "$dev" root tbf rate "$1" burst 64kb latency 100ms
    done
}

rx() { cat "/sys/class/net/$1/statistics/rx_bytes"; }

# Fetch a file ($2, default big.bin) $1 times in parallel; prints "nanoseconds bytes".
download() {
    local n="$1" file="${2:-big.bin}" start end total=0 pids=() i
    start=$(date +%s%N)
    for i in $(seq "$n"); do
        curl -s -o /dev/null -w '%{size_download}' --max-time 90 \
            "http://203.0.113.10:8080/$file" >"$WORK/dl.$i" &
        pids+=($!)
    done
    wait "${pids[@]}" || true
    end=$(date +%s%N)
    for i in $(seq "$n"); do total=$((total + $(cat "$WORK/dl.$i" 2>/dev/null || echo 0))); done
    echo "$((end - start)) $total"
}

mbit() { echo $(($2 * 8000 / $1)); } # nanoseconds bytes -> Mbit/s

DAEMON=""
start_daemon() { # mode [extra config]
    printf 'mode = "%s"\nproxy_autostart = false\nauto_weights = false\n%s' "$1" "${2:-}" \
        >/etc/smart-routing/config.toml
    "$SR" daemon >"$WORK/daemon.log" 2>&1 &
    DAEMON=$!
    PIDS+=("$DAEMON")
}
stop_daemon() { # signal
    kill "-$1" "$DAEMON" 2>/dev/null || true
    wait "$DAEMON" 2>/dev/null || true
}
timed() { # seconds command...: the command succeeds and takes no longer than that
    local limit=$(($1 * 1000000)) start=${EPOCHREALTIME/./}; shift
    "$@" || return 1
    (( ${EPOCHREALTIME/./} - start <= limit ))
}
wait_for() { # seconds command...
    local t="$1"; shift
    for _ in $(seq $((t * 4))); do "$@" && return 0; sleep 0.25; done
    return 1
}
both_nexthops() { ip route show default metric 10 | grep -q 'dev eth1' && ip route show default metric 10 | grep -q 'dev eth2'; }
vpn_up() { ip link show sr0 >/dev/null 2>&1 && ip route show 0.0.0.0/1 | grep -q sr0 && ip route show 128.0.0.0/1 | grep -q sr0; }
vpn_gone() { ! ip link show sr0 >/dev/null 2>&1 && ! ip route show 0.0.0.0/1 | grep -q .; }
our_route_gone() { ! ip route show default metric 10 | grep -q .; }
spread() { # bytes on eth1, bytes on eth2: each carries at least a quarter
    local a="$1" b="$2" t=$(($1 + $2))
    (( t > 0 && a * 4 >= t && b * 4 >= t ))
}

echo "route mode"
shape 40mbit
start_daemon route
check "the default route lists both uplinks" wait_for 20 both_nexthops
check "per-connection hashing is on" test "$(cat /proc/sys/net/ipv4/fib_multipath_hash_policy)" = 1
a=$(rx eth1); b=$(rx eth2)
# The kernel hashes each connection to a link, so many small downloads show the spread best.
read -r secs bytes < <(download 24 mid.bin)
a=$(($(rx eth1) - a)); b=$(($(rx eth2) - b))
echo "        24 downloads: $(mbit "$secs" "$bytes") Mbit/s, eth1 $((a >> 20)) MiB, eth2 $((b >> 20)) MiB"
check "both uplinks carry downloads" spread "$a" "$b"
check "more than one uplink's speed in total" test "$(mbit "$secs" "$bytes")" -gt 50
stop_daemon TERM
"$SR" cleanup >/dev/null 2>&1 || true
check "stopping and cleanup remove the route" our_route_gone

echo "VPN mode"
start_daemon vpn
check "sr0 and its /1 routes are up" wait_for 20 vpn_up
sleep 3
a=$(rx eth1); b=$(rx eth2)
read -r secs bytes < <(download 8)
a=$(($(rx eth1) - a)); b=$(($(rx eth2) - b))
echo "        8 downloads: $(mbit "$secs" "$bytes") Mbit/s, eth1 $((a >> 20)) MiB, eth2 $((b >> 20)) MiB"
check "all 8 downloads finished" test "$bytes" -eq $((8 * (24 << 20)))
check "both uplinks carry downloads" spread "$a" "$b"
check "more than one uplink's speed in total" test "$(mbit "$secs" "$bytes")" -gt 50
check "ping through VPN mode reaches a real host" ping -c 2 -W 3 203.0.113.10
check "ping to an address nobody has gets no answer" bash -c '! ping -c 2 -W 2 203.0.113.99'
switched() { # mode test: switch through the control socket, print how long until the test holds
    local start=$EPOCHREALTIME
    "$SR" mode "$1" >/dev/null || return 1
    wait_for 10 "$2" || return 1
    echo "        switched to $1 in $(( (${EPOCHREALTIME/./} - ${start/./}) / 1000 )) ms"
}
route_only() { both_nexthops && ! ip link show sr0 >/dev/null 2>&1; }
check "VPN mode to route mode within 2 s" timed 2 switched routes route_only
check "route mode back to VPN mode within 2 s" timed 2 switched vpn vpn_up
stop_daemon KILL
check "a crash takes sr0 and its routes away" wait_for 5 vpn_gone
"$SR" cleanup >/dev/null 2>&1 || true
check "cleanup leaves no IPv6 blocks" bash -c '! ip -6 route show | grep -q "unreachable"'

# --- a phone sharing its data through a SOCKS5 app, reached over a third uplink ---------------
ip link add eth3 type veth peer name upC netns "$NET"
ip addr add 10.3.0.2/24 dev eth3
ip link set eth3 up
ip route add default via 10.3.0.1 dev eth3 metric 300
R ip addr add 10.3.0.1/24 dev upC
R ip link set upC up
cat >"$WORK/socks5.py" <<'SOCKS'
import socket, struct, sys, threading
def exact(s, n):
    b = b""
    while len(b) < n:
        d = s.recv(n - len(b))
        if not d:
            raise OSError("closed")
        b += d
    return b
def pipe(a, b):
    try:
        while True:
            d = a.recv(65536)
            if not d:
                break
            b.sendall(d)
    except OSError:
        pass
    try:
        b.shutdown(socket.SHUT_WR)
    except OSError:
        pass
def serve(c):
    try:
        _, n = exact(c, 2); exact(c, n); c.sendall(b"\x05\x00")
        _, _, _, kind = exact(c, 4)
        if kind == 1: host = socket.inet_ntoa(exact(c, 4))
        elif kind == 3: host = exact(c, exact(c, 1)[0]).decode()
        else: host = socket.inet_ntop(socket.AF_INET6, exact(c, 16))
        port = struct.unpack("!H", exact(c, 2))[0]
        r = socket.create_connection((host, port), timeout=5)
        r.settimeout(None)
        c.sendall(b"\x05\x00\x00\x01\x00\x00\x00\x00\x00\x00")
        t = threading.Thread(target=pipe, args=(r, c), daemon=True)
        t.start(); pipe(c, r); t.join()
    except Exception:
        pass
    finally:
        c.close()
s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind((sys.argv[1], int(sys.argv[2]))); s.listen(256)
while True:
    c, _ = s.accept()
    threading.Thread(target=serve, args=(c,), daemon=True).start()
SOCKS
R python3 -I "$WORK/socks5.py" 10.3.0.1 1080 &
PIDS+=($!)
UPLINKS+=(upC)
shape 40mbit
PHONE='[[proxies]]
name = "phone"
kind = "socks5"
port = 1080
networks = ["eth3"]
'
three_nexthops() {
    local r
    r=$(ip route show default metric 10)
    grep -q 'dev eth1' <<<"$r" && grep -q 'dev eth2' <<<"$r" && grep -q 'dev srp0' <<<"$r"
}
phone_kept() { ! ip route show default metric 10 | grep -q 'dev eth3'; }

echo "phone proxy, route mode"
start_daemon route "$PHONE"
check "srp0 joins the route next to both direct links" wait_for 40 three_nexthops
check "the phone's own network is kept for the proxy" phone_kept
sleep 8
check "the route stays combined (no flip-flopping)" three_nexthops
a=$(rx eth1); b=$(rx eth2); c=$(rx eth3)
read -r secs bytes < <(download 24 mid.bin)
a=$(($(rx eth1) - a)); b=$(($(rx eth2) - b)); c=$(($(rx eth3) - c))
echo "        24 downloads: $(mbit "$secs" "$bytes") Mbit/s, eth1 $((a >> 20)), eth2 $((b >> 20)), phone $((c >> 20)) MiB"
check "the phone proxy carries part of the downloads" test $((c * 8)) -ge $((a + b + c))
check "all 24 downloads finished" test "$bytes" -eq $((24 * (6 << 20)))
stop_daemon TERM
"$SR" cleanup >/dev/null 2>&1 || true

echo "phone proxy, VPN mode"
start_daemon vpn "$PHONE"
check "sr0 is up with the phone configured" wait_for 20 vpn_up
sleep 6
a=$(rx eth1); b=$(rx eth2); c=$(rx eth3)
read -r secs bytes < <(download 12)
a=$(($(rx eth1) - a)); b=$(($(rx eth2) - b)); c=$(($(rx eth3) - c))
echo "        12 downloads: $(mbit "$secs" "$bytes") Mbit/s, eth1 $((a >> 20)), eth2 $((b >> 20)), phone $((c >> 20)) MiB"
check "all three connections carry downloads" test $((c * 8)) -ge $((a + b + c))
check "all 12 downloads finished" test "$bytes" -eq $((12 * (24 << 20)))
stop_daemon TERM
"$SR" cleanup >/dev/null 2>&1 || true

echo "app rule, VPN mode"
start_daemon vpn '[[apps]]
id = "curl"
connections = ["eth2"]
'
check "sr0 is up with an app rule" wait_for 20 vpn_up
sleep 3
a=$(rx eth1); b=$(rx eth2)
read -r secs bytes < <(download 6 mid.bin)
a=$(($(rx eth1) - a)); b=$(($(rx eth2) - b))
echo "        6 downloads by curl: $(mbit "$secs" "$bytes") Mbit/s, eth1 $((a >> 20)) MiB, eth2 $((b >> 20)) MiB"
check "curl keeps to eth2 as its rule says" test $((a * 20)) -lt $((b + 1))
check "all 6 downloads finished" test "$bytes" -eq $((6 * (6 << 20)))
stop_daemon TERM
"$SR" cleanup >/dev/null 2>&1 || true

if [[ "$MODE" == bench ]]; then
    echo "bench (no shaping)"
    shape off
    read -r secs bytes < <(download 1)
    echo "        direct, 1 download:   $(mbit "$secs" "$bytes") Mbit/s"
    read -r secs bytes < <(download 8)
    echo "        direct, 8 downloads:  $(mbit "$secs" "$bytes") Mbit/s"
    start_daemon vpn
    wait_for 20 vpn_up && sleep 3
    read -r secs bytes < <(download 1)
    echo "        VPN mode, 1 download: $(mbit "$secs" "$bytes") Mbit/s"
    read -r secs bytes < <(download 8)
    echo "        VPN mode, 8 downloads: $(mbit "$secs" "$bytes") Mbit/s"
    stop_daemon TERM
fi

echo
echo "$pass passed, $fail failed"
if ((fail > 0)); then
    echo "--- daemon log (last run)"
    tail -n 40 "$WORK/daemon.log"
    exit 1
fi
