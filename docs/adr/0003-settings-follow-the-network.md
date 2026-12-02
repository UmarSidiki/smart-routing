# 0003: Settings follow the network, not the adapter

Status: accepted 2026-12-02.

## Context

Adapter names change: a phone tether becomes `usb0` one day and `enp0s20u1` the next, and a USB
hotspot's subnet changes every session. A data allowance or a display name stored under the
adapter is therefore attached to the wrong network after lunch.

## Decision

A connection is keyed by its network:

1. the NetworkManager connection name for Wi-Fi and wired profiles;
2. `usb:<serial>` for a USB phone, ignored when two devices report the same serial;
3. otherwise the adapter name.

`Config::link_for` looks up the network key first and the adapter name second, so files written
before this change (`[links.wlan0]`) keep working.

## Consequences

- A 20 GB monthly allowance and the name "My phone" stay with the phone across hotspot subnets.
- Renaming a NetworkManager profile moves its settings with it.
- The report must mask these names, because they can identify a person's home network.
