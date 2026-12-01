"""Route changes must never leave a gap. Replace in place; delete only when nothing remains."""
import subprocess

import pytest

from smart_routing import routing
from smart_routing.models import RoutePlan, Uplink


@pytest.fixture
def ran(monkeypatch, tmp_path):
    cmds: list[list[str]] = []
    state = {"fail_replace": False}

    def fake_run(cmd, check=False, timeout=10.0):
        cmds.append(list(cmd))
        if state["fail_replace"] and "replace" in cmd and "default" in cmd:
            return subprocess.CompletedProcess(cmd, 2, "", "RTNETLINK answers: Network is unreachable")
        # Pretend the table has a managed default so a delete would be tried.
        out = "default via 1.1.1.1 dev x metric 10\n" if cmd[-3:-1] == ["default", "metric"] else ""
        return subprocess.CompletedProcess(cmd, 0, out, "")

    monkeypatch.setattr(routing, "_run", fake_run)
    monkeypatch.setattr(routing, "LOCK_PATH", tmp_path / "lock")
    monkeypatch.setattr(routing, "get_default_routes", lambda: [])
    monkeypatch.setattr(routing, "route_get", lambda t: "")
    return cmds, state


def deletes(cmds):
    return [c for c in cmds if c[:4] == ["ip", "-4", "route", "del"]]


def test_install_replaces_without_deleting_first(ran):
    cmds, _ = ran
    plan = RoutePlan(uplinks=[Uplink("eno1", "10.0.0.1"), Uplink("wlan0", "192.168.1.1")])
    res = routing.apply_plan(plan)
    assert res["ok"]
    assert deletes(cmds) == []
    assert any("replace" in c and "default" in c for c in cmds)


def test_failed_replace_keeps_the_old_route(ran):
    cmds, state = ran
    state["fail_replace"] = True
    plan = RoutePlan(uplinks=[Uplink("eno1", "10.0.0.1"), Uplink("wlan0", "192.168.1.1")])
    res = routing.apply_plan(plan)
    assert not res["ok"]
    assert deletes(cmds) == []  # nothing was removed, so the old route still works


def test_no_connections_removes_ours(ran):
    cmds, _ = ran
    res = routing.apply_plan(RoutePlan(uplinks=[]))
    assert res["ok"]
    assert deletes(cmds) != []


def test_proxy_host_route_is_replaced_not_deleted_first(ran):
    cmds, _ = ran
    plan = RoutePlan(
        proxy_ip="172.19.206.17", tun_up=True, proxy_underlying="wlan0", proxy_gateway="172.19.206.1",
        uplinks=[Uplink("eno1", "10.0.0.1"), Uplink("tun0", None, dev_only=True)],
    )
    routing.apply_plan(plan)
    assert deletes(cmds) == []
    assert any(c[:6] == ["ip", "-4", "route", "replace", "172.19.206.17/32", "via"] for c in cmds)


def test_a_hung_command_times_out(monkeypatch):
    def hang(cmd, **kw):
        raise subprocess.TimeoutExpired(cmd, kw.get("timeout", 0))

    monkeypatch.setattr(routing.subprocess, "run", hang)
    p = routing._run(["ip", "route"], timeout=0.1)
    assert p.returncode == 124 and "timed out" in p.stderr
