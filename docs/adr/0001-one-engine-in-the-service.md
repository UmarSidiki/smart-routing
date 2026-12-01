# 0001: One engine, in the background service

Status: accepted 2026-12-02.

## Context

The window used to run its own engine, probes and scheduler beside the service. That doubled the
probing, let the window disagree with what the kernel actually routed, and meant settings saved
in the window (a file the service never read) changed nothing.

## Decision

There is one engine. It runs in the background service and owns the scheduler, probes, route
mode, the local proxy, phone proxies and data counting. The window and `sr` talk to it over a
Unix socket at `/run/smart-routing/control.sock`, one JSON object per line.

The service owns `/etc/smart-routing/config.toml` (0600). Anyone may read the status and config
(passwords are never sent); only root and users listed in `/etc/smart-routing/users` may change
anything. The peer's uid is read from the socket, never from the message.

Without the service (macOS, Windows, or Linux before `sr install`) the window runs the same engine
in-process for the local proxy only, and produces the same snapshot type for its pages.

## Consequences

- One scheduler sees every flow, so the window's numbers are what is really routed.
- Settings changed in either the window or `sr` apply on the next round.
- The window cannot edit the system file directly, so it must have a running service or fall
  back to the user's own file.
