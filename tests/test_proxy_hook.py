"""The phone hook (99-tun2socks) must work for any user, not one hardcoded name."""
import re
import socket
import subprocess
import threading

import pytest
from pathlib import Path

from smart_routing import systemd_nm

HOOK = systemd_nm.RESOURCE_DIR / "99-tun2socks.dispatcher"


def _function(name: str) -> str:
    """Pull one shell function out of the hook so it can run on its own."""
    text = HOOK.read_text()
    m = re.search(rf"^{name}\(\) \{{.*?^\}}\n", text, re.S | re.M)
    assert m, f"{name} not found in hook"
    return m.group(0)


def test_hook_has_no_hardcoded_user():
    text = HOOK.read_text()
    assert 'TARGET_USER="@USER@"' in text   # filled in by Setup, never one fixed person
    assert "/home/" not in text
    assert "@USER@" in text and "@USER_HOME@" in text


def test_hook_is_rendered_for_the_real_user(monkeypatch):
    monkeypatch.setenv("SMART_ROUTING_HOME", "/home/alex")
    monkeypatch.delenv("PKEXEC_UID", raising=False)
    monkeypatch.delenv("SUDO_UID", raising=False)
    rendered = systemd_nm.render_asset(HOOK).decode()
    assert "@USER@" not in rendered and "@USER_HOME@" not in rendered
    assert 'WHITELIST="/home/alex/.config/tun2socks/whitelist.txt"' in rendered


def test_fresh_install_of_hook_is_rendered(tmp_path, monkeypatch):
    monkeypatch.setenv("SMART_ROUTING_HOME", "/home/alex")
    target = tmp_path / "99-tun2socks"

    real_path = Path

    def fake_path(p, *a):
        return target if str(p) == "/etc/NetworkManager/dispatcher.d/99-tun2socks" else real_path(p, *a)

    monkeypatch.setattr(systemd_nm, "Path", fake_path)
    res = systemd_nm.patch_99_tun2socks()
    assert res["status"] == "installed"
    written = target.read_text()
    assert "@USER@" not in written and "@USER_HOME@" not in written
    assert target.stat().st_mode & 0o777 == 0o755


def test_hook_does_not_need_nc():
    text = HOOK.read_text()
    assert "nc -z" not in text and "port_open" in text


def test_hook_syntax_is_valid():
    assert subprocess.run(["bash", "-n", str(HOOK)]).returncode == 0


def test_port_open_uses_bash_only():
    srv = socket.socket()
    srv.bind(("127.0.0.1", 0))
    srv.listen(1)
    port = srv.getsockname()[1]
    threading.Thread(target=lambda: srv.accept(), daemon=True).start()
    script = _function("port_open") + f'port_open 127.0.0.1 {port}'
    assert subprocess.run(["bash", "-c", script]).returncode == 0
    srv.close()
    script = _function("port_open") + f'port_open 127.0.0.1 {port}'
    assert subprocess.run(["bash", "-c", script]).returncode != 0


def _run_notify(tmp_path, user: str) -> str:
    log = tmp_path / "log"
    script = (
        f'logger() {{ shift 2; echo "$*" >> "{log}"; }}\n'
        f'LOG_TAG=t\nTARGET_USER={user}\n'
        + _function("notify_user")
        + 'notify_user "Title" "Message"\n'
    )
    # The hook skips its own banner when the alert watcher is set up. Say it is not, so this test
    # gives the same answer on a machine that has Smart Routing installed.
    fake = tmp_path / "bin"
    fake.mkdir(exist_ok=True)
    (fake / "systemctl").write_text("#!/bin/sh\nexit 1\n")
    (fake / "systemctl").chmod(0o755)
    subprocess.run(["bash", "-c", script], check=True, env={"PATH": f"{fake}:/usr/bin:/bin"})
    return log.read_text() if log.exists() else ""


def test_banner_failure_is_logged_for_unknown_user(tmp_path):
    assert "does not exist" in _run_notify(tmp_path, "no_such_user_xyz")


def test_banner_failure_is_logged_without_desktop_session(tmp_path):
    # root always exists, and has no session bus under /run/user/0 in a test run
    if Path("/run/user/0/bus").exists():
        return
    assert "no desktop session" in _run_notify(tmp_path, "root")


# ---------- root never writes into the user's home ----------

def test_hook_never_edits_a_file_in_the_home_folder():
    text = HOOK.read_text()
    assert "sed -i" not in text and "config.env" not in text
    assert "smart-routing phone-address" in text


def test_the_tunnel_service_reads_the_phone_address_after_the_users_settings():
    text = (systemd_nm.RESOURCE_DIR / "tun2socks.service").read_text()
    user_file = text.index("EnvironmentFile=@USER_HOME@/.config/tun2socks/config.env")
    runtime = text.index("EnvironmentFile=-/run/smart-routing/phone.env")
    assert user_file < runtime  # systemd lets a later file win
    assert "-/run" in text      # and a missing file is fine


def test_the_phone_address_is_written_where_only_root_can_write(tmp_path, monkeypatch):
    from smart_routing import state_file

    monkeypatch.setattr(state_file, "STATE_DIR", tmp_path / "run")
    assert state_file.record_phone_address("172.19.206.17")
    f = tmp_path / "run" / "phone.env"
    assert f.read_text() == 'PROXY_IP="172.19.206.17"\n' and f.stat().st_mode & 0o777 == 0o644
    assert not (tmp_path / "run" / "phone.env.tmp").exists()


@pytest.mark.parametrize("bad", ["", "999.1.1.1", "1.2.3", "::1", "1.2.3.4; reboot", '1.2.3.4"\nPROXY_PORT="1', "$(id)", "-h"])
def test_a_bad_phone_address_is_refused_and_nothing_is_written(tmp_path, monkeypatch, bad):
    from smart_routing import state_file

    monkeypatch.setattr(state_file, "STATE_DIR", tmp_path / "run")
    assert state_file.record_phone_address(bad) is False
    assert not (tmp_path / "run" / "phone.env").exists()


def test_phone_address_command_needs_root_and_a_plain_address(monkeypatch, tmp_path, capsys):
    from smart_routing import cli, state_file

    monkeypatch.setattr(state_file, "STATE_DIR", tmp_path / "run")
    monkeypatch.setattr(cli, "is_root", lambda: False)
    assert cli.main(["phone-address", "10.0.0.2"]) == 1
    monkeypatch.setattr(cli, "is_root", lambda: True)
    assert cli.main(["phone-address", "10.0.0.2"]) == 0
    assert cli.main(["phone-address", "nope"]) == 2
    assert 'PROXY_IP="10.0.0.2"' in (tmp_path / "run" / "phone.env").read_text()
