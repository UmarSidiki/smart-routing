"""Connection and speed tests.

Each test downloads from a test address for a few seconds. To test one
connection on its own, the socket is tied to that network adapter
(SO_BINDTODEVICE). That needs no root on Linux 5.7 and later.

Nothing here raises. Every function returns a dict with an `ok` flag and a
plain `error` message.
"""
from __future__ import annotations

import socket
import ssl
import threading
import time
from urllib.parse import urlsplit

from .config import DEFAULT_SPEEDTEST_URL as DEFAULT_URL
QUICK_SECONDS = 1.5
FULL_SECONDS = 5.0
COMBINED_STREAMS = 8

# Under these numbers a working connection is called slow.
SLOW_MBPS = 1.0
SLOW_LATENCY_MS = 800.0


def _split(url: str) -> tuple[str, int, str, bool]:
    u = urlsplit(url)
    if u.scheme not in ("http", "https") or not u.hostname:
        raise ValueError("The test address must start with http:// or https://")
    tls = u.scheme == "https"
    port = u.port or (443 if tls else 80)
    path = (u.path or "/") + (f"?{u.query}" if u.query else "")
    return u.hostname, port, path, tls


def probe(iface: str | None, url: str = DEFAULT_URL, seconds: float = FULL_SECONDS) -> dict:
    """Download for `seconds` over one adapter (or the shared route if None)."""
    result = {
        "iface": iface,
        "ok": False,
        "mbps": 0.0,
        "latency_ms": None,
        "bytes": 0,
        "seconds": 0.0,
        "error": "",
    }
    sock = None
    try:
        host, port, path, tls = _split(url)
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.settimeout(8.0)
        if iface:
            try:
                sock.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, iface.encode())
            except PermissionError:
                result["error"] = "This kernel needs root to test one connection on its own."
                return result
            except OSError as e:
                result["error"] = f"Could not use {iface}: {e.strerror or e}"
                return result
        addr = socket.getaddrinfo(host, port, socket.AF_INET, socket.SOCK_STREAM)[0][4]
        sock.connect(addr)
        if tls:
            sock = ssl.create_default_context().wrap_socket(sock, server_hostname=host)
        req = (
            f"GET {path} HTTP/1.1\r\nHost: {host}\r\n"
            "User-Agent: smart-routing-speedtest\r\nConnection: close\r\n\r\n"
        )
        sock.sendall(req.encode())
        # Time to the first reply. Connect time would only measure the local
        # tunnel program for a phone proxy, not the real path.
        sent_at = time.monotonic()

        total = 0
        started = None
        header_done = False
        buf = b""
        while True:
            chunk = sock.recv(65536)
            if not chunk:
                break
            if result["latency_ms"] is None:
                result["latency_ms"] = round((time.monotonic() - sent_at) * 1000, 1)
            if not header_done:
                buf += chunk
                end = buf.find(b"\r\n\r\n")
                if end == -1:
                    continue
                status = buf.split(b"\r\n", 1)[0].decode(errors="ignore")
                if " 200" not in status and " 206" not in status:
                    result["error"] = f"The test server answered: {status.strip()}"
                    return result
                chunk = buf[end + 4:]
                header_done = True
                started = time.monotonic()
            total += len(chunk)
            if started and time.monotonic() - started >= seconds:
                break
        if not header_done or started is None or total == 0:
            result["error"] = "No data came back."
            return result
        elapsed = max(time.monotonic() - started, 0.001)
        result.update(
            ok=True,
            bytes=total,
            seconds=round(elapsed, 2),
            mbps=round(total * 8 / elapsed / 1_000_000, 1),
        )
        return result
    except socket.gaierror:
        result["error"] = "Could not look up the test server. No internet, or DNS is down."
    except (socket.timeout, TimeoutError):
        result["error"] = "Timed out. This connection is not answering."
    except ssl.SSLError as e:
        result["error"] = f"Secure connection failed: {e.reason or e}"
    except OSError as e:
        result["error"] = e.strerror or str(e)
    except ValueError as e:
        result["error"] = str(e)
    finally:
        if sock is not None:
            try:
                sock.close()
            except OSError:
                pass
    return result


def verdict(r: dict) -> str:
    """One word for a result: Working, Slow or No internet."""
    if not r.get("ok"):
        return "No internet"
    if r.get("mbps", 0) < SLOW_MBPS or (r.get("latency_ms") or 0) > SLOW_LATENCY_MS:
        return "Slow"
    return "Working"


def test_connection(iface: str, url: str = DEFAULT_URL, quick: bool = True) -> dict:
    r = probe(iface, url, QUICK_SECONDS if quick else FULL_SECONDS)
    r["verdict"] = verdict(r)
    return r


def test_combined(url: str = DEFAULT_URL, seconds: float = FULL_SECONDS, streams: int = COMBINED_STREAMS) -> dict:
    """Several downloads at once over the shared route.

    Each stream is a separate flow, so the kernel spreads them across the Pool.
    """
    results: list[dict] = []
    lock = threading.Lock()

    def work():
        r = probe(None, url, seconds)
        with lock:
            results.append(r)

    threads = [threading.Thread(target=work, daemon=True) for _ in range(streams)]
    for t in threads:
        t.start()
    for t in threads:
        t.join(timeout=seconds + 15)

    good = [r for r in results if r.get("ok")]
    if not good:
        err = next((r["error"] for r in results if r.get("error")), "No data came back.")
        return {"iface": None, "ok": False, "mbps": 0.0, "streams": streams, "error": err, "verdict": "No internet"}
    window = max(r["seconds"] for r in good)
    total = sum(r["bytes"] for r in good)
    mbps = round(total * 8 / max(window, 0.001) / 1_000_000, 1)
    out = {"iface": None, "ok": True, "mbps": mbps, "streams": len(good), "error": "", "bytes": total, "seconds": window}
    out["verdict"] = verdict(out)
    return out


def describe_speed(results: list[dict], combined: dict | None, names: dict[str, str] | None = None) -> str:
    """Plain-English summary for the GUI and the CLI."""
    names = names or {}
    lines = []
    for r in results:
        label = names.get(r.get("iface") or "", r.get("iface") or "Shared route")
        if r.get("ok"):
            lines.append(f"  {label}: {r['mbps']} Mbps, answers in {r['latency_ms']} ms ({r.get('verdict', verdict(r))})")
        else:
            lines.append(f"  {label}: {r.get('verdict', 'No internet')}. {r.get('error', '')}".rstrip())
    if combined is not None:
        if combined.get("ok"):
            single = [r["mbps"] for r in results if r.get("ok")]
            tail = f" (your connections alone add up to {round(sum(single), 1)} Mbps)" if len(single) > 1 else ""
            lines += ["", f"All together: {combined['mbps']} Mbps{tail}"]
        else:
            lines += ["", f"All together: could not test. {combined.get('error', '')}".rstrip()]
    return "\n".join(lines)
