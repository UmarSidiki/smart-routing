from smart_routing import config, installer, plain


def test_main_switch_flag(tmp_path):
    flag = tmp_path / "disabled"
    assert config.is_enabled(str(flag))
    flag.write_text("x")
    assert not config.is_enabled(str(flag))


def test_setup_without_phone_skips_phone_files(monkeypatch):
    seen = []
    monkeypatch.setattr(installer, "install_asset", lambda name, dry_run=False: seen.append(name) or {"status": "would-install", "path": name})
    monkeypatch.setattr(installer, "patch_99_tun2socks", lambda dry_run=False: seen.append("dispatcher_99") or {"name": "dispatcher_99", "status": "would-patch"})
    steps = installer.install_assets(dry_run=True, phone=False)
    assert "tun2socks_service" not in seen and "dispatcher_99" not in seen
    skipped = {s.name: s.status for s in steps if s.status == "skipped"}
    assert skipped == {"tun2socks_service": "skipped", "dispatcher_99": "skipped"}
    seen.clear()
    installer.install_assets(dry_run=True, phone=True)
    assert "tun2socks_service" in seen and "dispatcher_99" in seen


def test_setup_report_says_phone_files_not_needed():
    res = {"results": [{"name": "tun2socks_service", "status": "skipped", "detail": "Not needed: no phone proxy"}]}
    assert "Phone tunnel service: not needed" in plain.describe_setup(res)


def test_missing_phone_files_are_not_a_problem():
    res = {"dependencies": [], "config_errors": [],
           "files": [{"path": "/etc/systemd/system/tun2socks.service", "exists": False, "optional": True}]}
    assert "Everything looks fine" in plain.describe_check(res)


# ---------- remove everything ----------

import os  # noqa: E402
import time  # noqa: E402
from pathlib import Path  # noqa: E402

HOOK = """#!/bin/bash
if ok; then
                systemctl start tun2socks.service
                logger -t x "started"

                # Recompute multipath routes after proxy comes up
                /usr/local/bin/smart-multipath.sh || true

                notify_user "Proxy Activated"
else
                systemctl stop tun2socks.service
                /usr/local/bin/smart-multipath.sh || true
fi
"""


def test_unpatch_removes_only_our_lines():
    out = installer.unpatch_hook_text(HOOK)
    assert "smart-multipath" not in out and "Recompute" not in out
    assert 'notify_user "Proxy Activated"' in out and "systemctl stop tun2socks.service" in out
    assert "\n\n\n" not in out
    assert installer.unpatch_hook_text(out) == out  # nothing more to remove


def test_backups_oldest_first_both_styles(tmp_path):
    svc = tmp_path / "tun2socks.service"
    svc.write_text("ours")
    old = tmp_path / "tun2socks.service.bak.smart-multipath"
    new = tmp_path / "tun2socks.service.bak.smart-routing.20261124-120000"
    old.write_text("original")
    new.write_text("older version of ours")
    now = time.time()
    os.utime(old, (now - 1000, now - 1000))
    os.utime(new, (now, now))
    assert installer.find_backups(svc) == [old, new]


def _fake_system(tmp_path, monkeypatch):
    owned = [tmp_path / n for n in ("smart-multipath.sh", "smart-routing", "90-smart-multipath", "99-multipath.conf", "weights")]
    for f in owned:
        f.write_text("x")
    switch = tmp_path / "smart-routing.d"
    switch.mkdir()
    hook = tmp_path / "99-tun2socks"
    hook.write_text(HOOK)
    hook.chmod(0o755)
    svc = tmp_path / "tun2socks.service"
    from smart_routing.systemd_nm import RESOURCE_DIR, render_asset
    svc.write_bytes(render_asset(RESOURCE_DIR / "tun2socks.service"))
    (tmp_path / "tun2socks.service.bak.smart-multipath").write_text("my original service")
    monkeypatch.setattr(installer, "OWNED_FILES", owned)
    monkeypatch.setattr(installer, "OWNED_DIRS", [switch])
    monkeypatch.setattr(installer, "PHONE_HOOK", hook)
    monkeypatch.setattr(installer, "SERVICE", svc)
    monkeypatch.setattr(installer, "is_root", lambda: True)
    monkeypatch.setattr(installer, "_run", lambda cmd, check=False: type("P", (), {"returncode": 0, "stderr": ""})())
    import smart_routing.routing as routing
    monkeypatch.setattr(routing, "clear_all", lambda ip: {"ok": True})
    return owned, switch, hook, svc


def test_remove_everything(tmp_path, monkeypatch):
    owned, switch, hook, svc = _fake_system(tmp_path, monkeypatch)
    preview = installer.uninstall(dry_run=True)
    assert all(f.exists() for f in owned) and "smart-multipath" in hook.read_text()  # preview changes nothing
    res = installer.uninstall()
    assert res["ok"] and not any(f.exists() for f in owned) and not switch.exists()
    assert hook.exists() and "smart-multipath" not in hook.read_text() and hook.stat().st_mode & 0o777 == 0o755
    assert svc.read_text() == "my original service"
    text = plain.describe_setup(res)
    assert text.startswith("Smart Routing was removed.") and "your original put back" in text
    assert text.count("Command line tool") == 1
    assert "would be removed" in plain.describe_setup(preview)


def test_remove_keeps_going_after_a_failure(tmp_path, monkeypatch):
    owned, switch, hook, svc = _fake_system(tmp_path, monkeypatch)
    def boom():
        raise PermissionError(13, "Permission denied")
    monkeypatch.setattr(installer, "OWNED_FILES", [type("F", (), {"exists": lambda self: True, "unlink": lambda self: boom(), "name": "weights", "__str__": lambda self: "/etc/smart-multipath.weights"})()] + owned[:1])
    res = installer.uninstall()
    statuses = {r["name"]: r["status"] for r in res["results"]}
    assert statuses["weights"] == "failed" and statuses["smart-multipath.sh"] == "removed"
    assert statuses["tun2socks_service"] == "restored"  # later steps still ran
    assert not res["ok"] and "did not finish" in plain.describe_setup(res)
