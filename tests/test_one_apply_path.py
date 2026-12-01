"""One routing implementation, run safely when events arrive in bursts."""
import fcntl
import subprocess

import pytest

from smart_routing import config, routing, state_file, systemd_nm
from smart_routing.config import Tun2SocksConfig
from smart_routing.models import RoutePlan, Uplink

SHIM = systemd_nm.RESOURCE_DIR / "smart-multipath.sh"


@pytest.fixture
def paths(monkeypatch, tmp_path):
    monkeypatch.setattr(routing, "LOCK_PATH", tmp_path / "lock")
    monkeypatch.setattr(routing, "DIRTY_PATH", tmp_path / "dirty")
    monkeypatch.setattr(state_file, "STATE_DIR", tmp_path / "run")
    monkeypatch.setattr(state_file, "STATE_PATH", tmp_path / "run" / "state.json")
    return tmp_path


# ---------- the old script is now a thin shim ----------

def test_shim_only_calls_the_cli_and_never_fails():
    text = SHIM.read_text()
    assert "smart-routing apply" in text and text.rstrip().endswith("exit 0")
    assert "source " not in text and "ip -4 route" not in text  # no second copy of the rules
    assert subprocess.run(["sh", "-n", str(SHIM)]).returncode == 0
    assert len(text.splitlines()) < 25


def test_shim_exits_zero_even_when_apply_fails(tmp_path):
    fake = tmp_path / "bin"
    fake.mkdir()
    log = tmp_path / "log"
    (fake / "logger").write_text(f'#!/bin/sh\necho "$@" >> {log}\n')
    (fake / "logger").chmod(0o755)
    script = SHIM.read_text().replace("/usr/local/bin/smart-routing", str(fake / "smart-routing"))
    (fake / "smart-routing").write_text("#!/bin/sh\nexit 1\n")
    (fake / "smart-routing").chmod(0o755)
    run = tmp_path / "shim.sh"
    run.write_text(script)
    p = subprocess.run(["sh", str(run)], env={"PATH": f"{fake}:/usr/bin:/bin"})
    assert p.returncode == 0
    assert "did not finish" in log.read_text()


# ---------- bursts of events ----------

def test_a_caller_that_finds_the_lock_taken_leaves_a_mark(paths):
    with routing.LOCK_PATH.open("w") as held:
        fcntl.flock(held.fileno(), fcntl.LOCK_EX)
        res = routing.run_coalesced(lambda: pytest.fail("must not run while locked"))
    assert res == {"ok": True, "skipped": "lock-held"}
    assert routing.DIRTY_PATH.exists()  # the holder will see this and go around again


def test_the_holder_goes_around_again_when_an_event_arrived(paths):
    calls = []

    def once():
        calls.append(1)
        if len(calls) == 1:
            routing.DIRTY_PATH.touch()  # an event arrives while we are working
        return {"ok": True, "round": len(calls)}

    res = routing.run_coalesced(once)
    assert len(calls) == 2 and res["round"] == 2
    assert not routing.DIRTY_PATH.exists()


def test_no_extra_round_when_nothing_arrived(paths):
    calls = []
    routing.run_coalesced(lambda: calls.append(1) or {"ok": True})
    assert len(calls) == 1


def test_a_constant_stream_of_events_cannot_loop_forever(paths):
    calls = []

    def once():
        calls.append(1)
        routing.DIRTY_PATH.touch()
        return {"ok": True}

    routing.run_coalesced(once)
    assert len(calls) == routing.MAX_ROUNDS


def test_a_failing_run_still_releases_the_lock(paths):
    with pytest.raises(RuntimeError):
        routing.run_coalesced(lambda: (_ for _ in ()).throw(RuntimeError("boom")))
    assert routing.run_coalesced(lambda: {"ok": True}) == {"ok": True}


# ---------- apply_current ----------

def test_apply_looks_at_the_network_fresh_each_round(paths, monkeypatch):
    plans = []

    def fake_plan(cfg, weights_path=""):
        plans.append(1)
        if len(plans) == 1:
            routing.DIRTY_PATH.touch()
        return RoutePlan(uplinks=[Uplink("eno1", "10.0.0.1")], actions=["x"])

    monkeypatch.setattr(routing, "build_route_plan", fake_plan)
    monkeypatch.setattr(routing, "apply_plan", lambda plan: {"ok": True, "changes": [], "warnings": []})
    monkeypatch.setattr(routing, "log_line", lambda m: None)
    routing.apply_current(Tun2SocksConfig(), weights_path="/nonexistent", disabled_flag="/nonexistent-flag")
    assert len(plans) == 2


def test_apply_records_the_outcome_and_logs_it(paths, monkeypatch):
    logged = []
    plan = RoutePlan(uplinks=[Uplink("eno1", "10.0.0.1")], actions=["install single default"])
    monkeypatch.setattr(routing, "build_route_plan", lambda cfg, weights_path="": plan)
    monkeypatch.setattr(routing, "apply_plan", lambda p: {"ok": True, "changes": ["ip route replace"], "warnings": ["careful"]})
    monkeypatch.setattr(routing, "log_line", logged.append)
    routing.apply_current(Tun2SocksConfig(), weights_path="/nonexistent", disabled_flag="/nonexistent-flag")
    assert "install single default" in logged and "WARNING: careful" in logged
    saved = state_file.read()
    assert saved["apply"]["ok"] and saved["apply"]["changes"] == ["ip route replace"] and saved["applied_at"] > 0


def test_turned_off_clears_routes_and_says_so(paths, monkeypatch, tmp_path):
    flag = tmp_path / "disabled"
    flag.write_text("off")
    cleared = []
    monkeypatch.setattr(routing, "build_route_plan", lambda cfg, weights_path="": RoutePlan())
    monkeypatch.setattr(routing, "clear_all", lambda ip: cleared.append(ip) or {"ok": True})
    monkeypatch.setattr(routing, "log_line", lambda m: None)
    routing.apply_current(Tun2SocksConfig(), weights_path="/nonexistent", disabled_flag=str(flag))
    assert cleared


def test_log_line_does_nothing_without_root(monkeypatch):
    monkeypatch.setattr(routing.os, "geteuid", lambda: 1000)
    monkeypatch.setattr(routing.subprocess, "run", lambda *a, **k: pytest.fail("must not log"))
    routing.log_line("hello")


# ---------- the user's config is data, not code ----------

BAD = {
    "PROXY_IP": '"$(touch /tmp/x)"',
    "TUN_INTERFACE": '"tun0; touch /tmp/x"',
    "PROXY_MODE": "hacked",
    "PROXY_WIFI": "--help",
}


def test_bad_config_values_fall_back_to_defaults(tmp_path):
    f = tmp_path / "config.env"
    f.write_text("\n".join(f"{k}={v}" for k, v in BAD.items()) + "\n")
    safe, dropped = Tun2SocksConfig.load(f).sanitized()
    assert set(dropped) == set(BAD)
    assert (safe.proxy_ip, safe.tun_interface, safe.proxy_mode, safe.proxy_wifi) == ("", "tun0", "auto", "auto")


def test_good_config_values_are_kept(tmp_path):
    f = tmp_path / "config.env"
    f.write_text('PROXY_IP="172.19.206.17"\nTUN_INTERFACE="tun1"\nPROXY_MODE="manual"\nPROXY_WIFI="wlp3s0"\n')
    safe, dropped = Tun2SocksConfig.load(f).sanitized()
    assert dropped == [] and safe.proxy_ip == "172.19.206.17" and safe.tun_interface == "tun1"


def test_ipv6_or_flag_like_proxy_address_is_dropped():
    for bad in ("::1", "-h", "1.2.3", "999.1.1.1"):
        assert Tun2SocksConfig(proxy_ip=bad).sanitized()[1] == ["PROXY_IP"]


def test_a_fake_tun2socks_process_cannot_inject_a_flag(monkeypatch):
    out = "123 tun2socks -device tun0 -proxy socks5://--evil:1080\n456 tun2socks -device -x -proxy socks5://10.0.0.5:1080\n"
    monkeypatch.setattr(config.subprocess, "run", lambda *a, **k: type("P", (), {"stdout": out})())
    assert config.detect_proxy() is None
    out = "123 tun2socks -device tun0 -proxy socks5://172.19.206.17:1080\n"
    assert config.detect_proxy()["ip"] == "172.19.206.17"


# ---------- events and state ----------

def test_events_are_recorded_and_read_back(paths):
    assert state_file.record_event("proxy-not-found", "Nothing answered\non 10.0.0.1")
    ev = state_file.read()["last_event"]
    assert ev["name"] == "proxy-not-found" and "\n" not in ev["detail"] and ev["time"] > 0


def test_unknown_events_are_refused(paths):
    assert not state_file.record_event("rm -rf")
    assert state_file.read() == {}


def test_detail_is_short_and_printable():
    assert len(state_file.clean_detail("x" * 999)) == state_file.MAX_DETAIL
    assert state_file.clean_detail("a\x00b\x1b[31m c") == "ab[31m c"


def test_a_broken_state_file_reads_as_empty(paths):
    state_file.STATE_DIR.mkdir()
    state_file.STATE_PATH.write_text("{not json")
    assert state_file.read() == {}
    state_file.STATE_PATH.write_text("[1,2]")
    assert state_file.read() == {}


def test_state_file_is_readable_by_everyone(paths):
    state_file.record_event("proxy-connected")
    assert state_file.STATE_PATH.stat().st_mode & 0o777 == 0o644


def test_event_command_needs_root(monkeypatch, capsys):
    from smart_routing import cli

    monkeypatch.setattr(cli, "is_root", lambda: False)
    assert cli.main(["event", "proxy-connected"]) == 1
    assert "runs as root" in capsys.readouterr().err


def test_event_command_records_when_root(paths, monkeypatch):
    from smart_routing import cli

    monkeypatch.setattr(cli, "is_root", lambda: True)
    assert cli.main(["event", "proxy-disconnected", "Pixel"]) == 0
    assert state_file.read()["last_event"]["detail"] == "Pixel"


def test_every_event_has_a_plain_sentence():
    from smart_routing import plain

    for name in state_file.EVENTS:
        sentence = plain.describe_event({"name": name})
        assert sentence and sentence.endswith(".")
        assert "tun2socks" not in sentence and "gateway" not in sentence.lower()
    assert plain.describe_event(None) == "" and plain.describe_event({"name": "weird"}) == ""


def test_status_json_carries_the_last_event(paths, monkeypatch):
    from smart_routing import status

    state_file.record_event("proxy-connected")
    monkeypatch.setattr(status, "build_route_plan", lambda cfg, w: RoutePlan())
    monkeypatch.setattr(status, "get_default_routes", lambda: [])
    monkeypatch.setattr(status, "route_get", lambda ip: "")
    monkeypatch.setattr(status.subprocess, "run", lambda *a, **k: type("P", (), {"stdout": "inactive"})())
    data = status.get_status_data("/nonexistent", "/nonexistent")
    assert data["last_event"]["name"] == "proxy-connected"
    assert "applied_at" in data and "program_files" in data
