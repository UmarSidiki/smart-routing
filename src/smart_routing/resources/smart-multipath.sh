#!/usr/bin/env bash
set -euo pipefail

# smart-multipath.sh - dynamic multi-WAN per-connection load balancing
# Idempotent. Inspects live interfaces/routes at runtime.

TAG="smart-multipath"
CONFIG_FILE="@USER_HOME@/.config/tun2socks/config.env"
WEIGHTS_FILE="/etc/smart-multipath.weights"
DISABLED_FLAG="/etc/smart-routing/disabled"
METRIC=10
PROXY_METRIC=5

log() {
  local msg="$*"
  logger -t "$TAG" -- "$msg"
  echo "[$TAG] $msg"
}

# Optional per-interface weights: "iface weight" per line, # comments allowed.
get_weight() {
  local iface="$1"
  local w=""
  if [[ -f "$WEIGHTS_FILE" ]]; then
    w=$(awk -v i="$iface" '$1==i && $2 ~ /^[0-9]+$/ {print $2; exit}' "$WEIGHTS_FILE" 2>/dev/null || true)
  fi
  if [[ -z "$w" ]]; then
    case "$iface" in
      tun0) w="${WEIGHT_TUN0:-1}" ;;
      *)    w=1 ;;
    esac
  fi
  # 0 means the connection is switched off. Anything unreadable becomes 1.
  [[ "$w" =~ ^[0-9]+$ ]] || w=1
  echo "$w"
}

# Load tun2socks config
PROXY_IP=""
TUN_INTERFACE="tun0"
if [[ -f "$CONFIG_FILE" ]]; then
  # shellcheck disable=SC1090
  source "$CONFIG_FILE"
fi
PROXY_IP="${PROXY_IP:-}"
TUN_INTERFACE="${TUN_INTERFACE:-tun0}"
# auto: use the phone tunnel if there is one. manual: only use the values above.
# off: ignore the phone tunnel completely.
PROXY_MODE="${PROXY_MODE:-auto}"

# In auto mode with no PROXY_IP set, read it from the running tun2socks.
if [[ -z "$PROXY_IP" && "$PROXY_MODE" == "auto" ]]; then
  PROXY_IP=$(pgrep -a -x tun2socks 2>/dev/null \
    | sed -n 's/.*-proxy [a-z0-9]*:\/\/\([^:\/ ]*\):[0-9]*.*/\1/p' | head -n1 || true)
fi

iface_up() {
  local iface="$1"
  [[ -d "/sys/class/net/$iface" ]] || return 1
  ip link show dev "$iface" 2>/dev/null | grep -q 'state UP\|state UNKNOWN'
}

iface_has_ipv4() {
  local iface="$1"
  ip -4 -o addr show dev "$iface" scope global 2>/dev/null | grep -q .
}

get_gateway() {
  local iface="$1"
  ip -4 route show default dev "$iface" 2>/dev/null \
    | awk '/^default/ {for(i=1;i<=NF;i++) if($i=="via") {print $(i+1); exit}}'
}

get_src() {
  local iface="$1"
  ip -4 -o addr show dev "$iface" scope global 2>/dev/null | awk '{print $4}' | cut -d/ -f1 | head -n1
}

is_candidate_iface() {
  local iface="$1"
  [[ "$iface" =~ ^(eno|enp|ens|eth|usb|wlan|wlp|wwan) ]]
}

# Check whether IP is in any IPv4 subnet assigned to iface
ip_in_iface_subnet() {
  local iface="$1" ipaddr="$2"
  python3 - "$iface" "$ipaddr" <<'PY'
import ipaddress, subprocess, sys
iface, target = sys.argv[1], sys.argv[2]
try:
    t = ipaddress.ip_address(target)
except Exception:
    sys.exit(1)
try:
    out = subprocess.check_output(["ip", "-4", "-o", "addr", "show", "dev", iface], text=True)
except Exception:
    sys.exit(1)
for line in out.splitlines():
    parts = line.split()
    if len(parts) < 4:
        continue
    cidr = parts[3]
    try:
        if t in ipaddress.ip_interface(cidr).network:
            sys.exit(0)
    except Exception:
        pass
sys.exit(1)
PY
}

# Determine underlying interface for PROXY_IP (not tun0)
find_proxy_underlying_iface() {
  local proxy_ip="$1"
  [[ -n "$proxy_ip" ]] || return 1

  # Prefer route-get result if it doesn't point at tun0
  local route_dev
  route_dev=$(ip -4 route get "$proxy_ip" 2>/dev/null | awk '{for(i=1;i<=NF;i++) if($i=="dev") {print $(i+1); exit}}')
  if [[ -n "$route_dev" && "$route_dev" != "$TUN_INTERFACE" ]] && is_candidate_iface "$route_dev"; then
    echo "$route_dev"
    return 0
  fi

  # Fallback: find candidate iface whose subnet contains proxy IP
  local iface
  while IFS= read -r iface; do
    [[ -n "$iface" ]] || continue
    is_candidate_iface "$iface" || continue
    iface_up "$iface" || continue
    if ip_in_iface_subnet "$iface" "$proxy_ip"; then
      echo "$iface"
      return 0
    fi
  done < <(ip -o link show | awk -F': ' '{print $2}')

  # Last fallback: first wlan with gateway
  while IFS= read -r iface; do
    [[ "$iface" == wlan* ]] || continue
    iface_up "$iface" || continue
    [[ -n "$(get_gateway "$iface")" ]] && { echo "$iface"; return 0; }
  done < <(ip -o link show | awk -F': ' '{print $2}')

  return 1
}

# Remove all default routes at our managed metric
clear_managed_defaults() {
  # Delete all default routes with our metric
  while ip -4 route show default metric "$METRIC" 2>/dev/null | grep -q '^default'; do
    ip -4 route del default metric "$METRIC" 2>/dev/null || break
  done
}

# Remove stale proxy host route if it does not match desired
clear_proxy_host_route() {
  if [[ -n "$PROXY_IP" ]]; then
    while ip -4 route show "$PROXY_IP/32" 2>/dev/null | grep -q "$PROXY_IP"; do
      ip -4 route del "$PROXY_IP/32" 2>/dev/null || break
    done
  fi
}

main() {
  exec 9>/run/smart-multipath.lock
  flock -n 9 || { log "Another instance running, exiting"; exit 0; }

  # Main switch: when turned off, remove our routes and leave normal internet alone.
  if [[ -e "$DISABLED_FLAG" ]]; then
    clear_managed_defaults
    clear_proxy_host_route
    log "Smart Routing is turned off; normal internet is in use"
    return 0
  fi

  local tun_up=0
  # Use the tunnel only when the proxy it leads to is known. Without PROXY_IP
  # it cannot be protected from looping, and it may be an unrelated VPN.
  if [[ "$PROXY_MODE" != "off" && -n "$PROXY_IP" ]] && iface_up "$TUN_INTERFACE"; then
    tun_up=1
  fi

  local proxy_underlying=""
  local proxy_gw=""
  if [[ "$tun_up" -eq 1 && -n "$PROXY_IP" ]]; then
    proxy_underlying=$(find_proxy_underlying_iface "$PROXY_IP" || true)
    if [[ -n "$proxy_underlying" ]]; then
      proxy_gw=$(get_gateway "$proxy_underlying")
      # Pin PROXY_IP/32 to underlying iface/gateway so tun2socks never loops
      clear_proxy_host_route
      if [[ -n "$proxy_gw" ]]; then
        ip -4 route replace "$PROXY_IP/32" via "$proxy_gw" dev "$proxy_underlying" metric "$PROXY_METRIC"
        log "Pinned $PROXY_IP/32 via $proxy_gw dev $proxy_underlying metric $PROXY_METRIC"
      else
        ip -4 route replace "$PROXY_IP/32" dev "$proxy_underlying" metric "$PROXY_METRIC"
        log "Pinned $PROXY_IP/32 dev $proxy_underlying metric $PROXY_METRIC (no gateway)"
      fi
    else
      log "WARNING: tun0 up but could not determine underlying interface for PROXY_IP=$PROXY_IP; leaving host route untouched"
    fi
  else
    # tun0 down: clean stale proxy host route
    if [[ -n "$PROXY_IP" ]] && ip -4 route show "$PROXY_IP/32" 2>/dev/null | grep -q "$PROXY_IP"; then
      clear_proxy_host_route
      log "Removed stale $PROXY_IP/32 host route (tun0 down)"
    fi
  fi

  # Build uplink pool
  local -a nexthops=()
  local -a uplink_desc=()
  local iface gw weight

  # Physical/tethered/wlan candidates
  while IFS= read -r iface; do
    [[ -n "$iface" ]] || continue
    is_candidate_iface "$iface" || continue
    iface_up "$iface" || continue
    iface_has_ipv4 "$iface" || continue
    gw=$(get_gateway "$iface")
    [[ -n "$gw" ]] || continue

    if [[ "$tun_up" -eq 1 && -n "$proxy_underlying" && "$iface" == "$proxy_underlying" ]]; then
      log "Excluding $iface from multipath pool (underlying PROXY_IP interface while tun0 up)"
      continue
    fi

    weight=$(get_weight "$iface")
    if [[ "$weight" -eq 0 ]]; then
      log "Skipping $iface (switched off)"
      continue
    fi
    nexthops+=("nexthop" "via" "$gw" "dev" "$iface" "weight" "$weight")
    uplink_desc+=("$iface(via $gw,w=$weight)")
  done < <(ip -o link show | awk -F': ' '{print $2}')

  # Add tun0 as Pixel 8 nexthop when active
  if [[ "$tun_up" -eq 1 ]]; then
    weight=$(get_weight "$TUN_INTERFACE")
    if [[ "$weight" -eq 0 ]]; then
      log "Skipping $TUN_INTERFACE (switched off)"
    else
      nexthops+=("nexthop" "dev" "$TUN_INTERFACE" "weight" "$weight")
      uplink_desc+=("$TUN_INTERFACE(dev,w=$weight)")
    fi
  fi

  clear_managed_defaults

  if [[ "${#nexthops[@]}" -eq 0 ]]; then
    log "No active uplinks with gateways found; no metric $METRIC default installed"
    return 0
  fi

  # Count nexthops (each nexthop has 5 or 6 tokens; easier count by desc)
  if [[ "${#uplink_desc[@]}" -ge 2 ]]; then
    ip -4 route replace default metric "$METRIC" "${nexthops[@]}"
    log "Installed multipath default metric $METRIC: ${uplink_desc[*]}"
  else
    # Single uplink
    local single_desc="${uplink_desc[0]}"
    if [[ "$single_desc" == "$TUN_INTERFACE"* ]]; then
      ip -4 route replace default metric "$METRIC" dev "$TUN_INTERFACE"
      log "Installed single default metric $METRIC via $TUN_INTERFACE"
    else
      # parse first uplink from nexthops (via gw dev iface weight w)
      local gw1="" dev1=""
      gw1=$(echo "$single_desc" | sed -n 's/.*via \([^,]*\),.*/\1/p')
      dev1=$(echo "$single_desc" | sed -n 's/^\([^(]*\)(.*/\1/p')
      if [[ -n "$gw1" && -n "$dev1" ]]; then
        ip -4 route replace default metric "$METRIC" via "$gw1" dev "$dev1"
        log "Installed single default metric $METRIC via $gw1 dev $dev1"
      else
        log "WARNING: could not parse single uplink: $single_desc"
      fi
    fi
  fi

  # Log resulting state
  ip -4 route show default | while IFS= read -r line; do log "route: $line"; done
}

main "$@"
