"""Hear about network changes from the kernel, with the standard library only.

The service uses this to wake up when a connection comes or goes, instead of
waiting for NetworkManager. It reads three kinds of message: a link goes up or
down, an address is added or removed, and a default route changes.

Our own route (metric 10) is ignored. Otherwise every change the service makes
would wake it up again.
"""
from __future__ import annotations

import socket
import struct
from typing import Callable, NamedTuple

from .discovery import is_candidate_iface

RTMGRP_LINK = 0x1
RTMGRP_IPV4_IFADDR = 0x10
RTMGRP_IPV4_ROUTE = 0x40

RTM_NEWLINK, RTM_DELLINK = 16, 17
RTM_NEWADDR, RTM_DELADDR = 20, 21
RTM_NEWROUTE, RTM_DELROUTE = 24, 25

IFLA_IFNAME = 3
RTA_PRIORITY = 6
RTA_TABLE = 15
RT_TABLE_MAIN = 254
AF_INET = socket.AF_INET
OUR_METRIC = 10

_HDR = struct.Struct("=IHHII")        # length, type, flags, sequence, pid
_IFINFO = struct.Struct("=BxHiII")    # family, type, index, flags, change
_IFADDR = struct.Struct("=BBBBI")     # family, prefix length, flags, scope, index
_RTMSG = struct.Struct("=BBBBBBBBI")  # family, dst len, src len, tos, table, protocol, scope, type, flags
_RTATTR = struct.Struct("=HH")        # length, type


class Event(NamedTuple):
    kind: str  # link, addr or route
    name: str  # adapter name, or "" for a route


def open_socket() -> socket.socket:
    """A socket that receives link, address and IPv4 route changes. Needs no root."""
    sock = socket.socket(socket.AF_NETLINK, socket.SOCK_RAW, socket.NETLINK_ROUTE)
    sock.bind((0, RTMGRP_LINK | RTMGRP_IPV4_IFADDR | RTMGRP_IPV4_ROUTE))
    sock.setblocking(False)
    return sock


def _attrs(buf: bytes, offset: int):
    while offset + _RTATTR.size <= len(buf):
        length, typ = _RTATTR.unpack_from(buf, offset)
        if length < _RTATTR.size:
            return
        yield typ & 0x3FFF, buf[offset + _RTATTR.size: offset + length]
        offset += (length + 3) & ~3


def parse(data: bytes, ifname: Callable[[int], str] = socket.if_indextoname) -> list[Event]:
    """Turn raw netlink bytes into the events that matter. Never raises on bad input."""
    events: list[Event] = []
    off = 0
    while off + _HDR.size <= len(data):
        length, typ, _flags, _seq, _pid = _HDR.unpack_from(data, off)
        if length < _HDR.size or off + length > len(data):
            break
        body = off + _HDR.size
        try:
            ev = _one(typ, data[:off + length], body, ifname)
        except (struct.error, OSError, UnicodeDecodeError):
            ev = None
        if ev:
            events.append(ev)
        off += (length + 3) & ~3
    return events


def _one(typ: int, buf: bytes, body: int, ifname: Callable[[int], str]) -> Event | None:
    if typ in (RTM_NEWLINK, RTM_DELLINK):
        _family, _t, _index, _flags, _change = _IFINFO.unpack_from(buf, body)
        for atype, payload in _attrs(buf, body + _IFINFO.size):
            if atype == IFLA_IFNAME:
                name = payload.split(b"\0", 1)[0].decode()
                return Event("link", name) if _wanted_name(name) else None
        return None
    if typ in (RTM_NEWADDR, RTM_DELADDR):
        family, _plen, _fl, _scope, index = _IFADDR.unpack_from(buf, body)
        if family != AF_INET:
            return None
        name = ifname(index)
        return Event("addr", name) if _wanted_name(name) else None
    if typ in (RTM_NEWROUTE, RTM_DELROUTE):
        family, dst_len, _src, _tos, table, _proto, _scope, _rtype, _fl = _RTMSG.unpack_from(buf, body)
        if family != AF_INET or dst_len != 0:
            return None  # only default routes matter
        priority = None
        for atype, payload in _attrs(buf, body + _RTMSG.size):
            if atype == RTA_TABLE and len(payload) >= 4:
                table = struct.unpack("=I", payload[:4])[0]
            elif atype == RTA_PRIORITY and len(payload) >= 4:
                priority = struct.unpack("=I", payload[:4])[0]
        if table != RT_TABLE_MAIN or priority == OUR_METRIC:
            return None
        return Event("route", "")
    return None


def _wanted_name(name: str) -> bool:
    """Real connections and the proxy tunnel. Not docker, bridges or veth churn."""
    return is_candidate_iface(name) or name.startswith("tun")
