"""Safety net for the whole suite: no test may touch the real system.

Developers (and the author) run these tests on machines that have Smart Routing installed. A test
that forgets to isolate itself could then read, change or even try to delete the real installed
files, or call the real `systemctl`. So every system path and every system command is redirected
to a scratch folder by default. A test that needs its own paths simply sets them again.
"""
import subprocess

import pytest

from smart_routing import installer, program_files, routing, state_file


@pytest.fixture(autouse=True)
def _never_touch_the_real_system(tmp_path, monkeypatch):
    nowhere = tmp_path / "not-the-real-system"
    monkeypatch.setattr(program_files, "INSTALL_ROOT", nowhere / "usr/lib/smart-routing")
    monkeypatch.setattr(program_files, "HELPER_PATH", nowhere / "usr/libexec/smart-routing/helper")
    monkeypatch.setattr(program_files, "POLICY_PATH", nowhere / "usr/share/polkit-1/actions/org.smartrouting.policy")
    monkeypatch.setattr(installer, "DAEMON_UNIT", nowhere / "etc/systemd/system/smart-routing.service")
    monkeypatch.setattr(installer, "NOTIFY_FILES", [nowhere / "usr/lib/systemd/user/smart-routing-notify.path",
                                                    nowhere / "usr/lib/systemd/user/smart-routing-notify.service"])
    monkeypatch.setattr(installer, "OWNED_FILES", [])
    monkeypatch.setattr(installer, "OWNED_DIRS", [])
    monkeypatch.setattr(installer, "PHONE_HOOK", nowhere / "etc/NetworkManager/dispatcher.d/99-tun2socks")
    monkeypatch.setattr(installer, "SERVICE", nowhere / "etc/systemd/system/tun2socks.service")
    monkeypatch.setattr(state_file, "STATE_DIR", nowhere / "run/smart-routing")
    monkeypatch.setattr(state_file, "STATE_PATH", nowhere / "run/smart-routing/state.json")
    monkeypatch.setattr(routing, "LOCK_PATH", nowhere / "run/smart-multipath.lock")
    monkeypatch.setattr(routing, "DIRTY_PATH", nowhere / "run/smart-multipath.dirty")
    # No real systemctl / sysctl / pacman from Setup or removal. Tests that check the commands patch this again.
    monkeypatch.setattr(installer, "_run", lambda cmd, check=False: subprocess.CompletedProcess(cmd, 0, "", ""))
    program_files.tree_is_trusted.cache_clear()
    program_files.tree_id.cache_clear()
