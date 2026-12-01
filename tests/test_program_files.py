"""Privileged commands run a root-owned copy of the code, never the user's folder."""
import os
import subprocess
import xml.etree.ElementTree as ET

import pytest

from smart_routing import installer, program_files as pf, privileges
from smart_routing.privileges import SetupNeeded, with_package_path

CLI = ["/usr/bin/python3", "-m", "smart_routing.cli"]


@pytest.fixture
def untrusted(monkeypatch):
    monkeypatch.setattr(pf, "tree_is_trusted", lambda: False)
    monkeypatch.setattr(pf, "helper_ready", lambda: False)
    monkeypatch.delenv(privileges.ALLOW_TREE_ENV, raising=False)


# ---------- choosing how to run as root ----------

def test_helper_is_used_when_ready(monkeypatch):
    monkeypatch.setattr(pf, "helper_ready", lambda: True)
    out = with_package_path(CLI + ["shares", "eno1=2", "--weights", "/etc/w"])
    assert out == [str(pf.HELPER_PATH), "shares", "eno1=2", "--weights", "/etc/w"]


def test_global_options_before_the_command_are_skipped(monkeypatch):
    monkeypatch.setattr(pf, "helper_ready", lambda: True)
    out = with_package_path(CLI + ["--config", "/x", "--weights", "/y", "apply"])
    assert out[0] == str(pf.HELPER_PATH) and out[-1] == "apply"


def test_setup_never_goes_through_the_helper(monkeypatch):
    monkeypatch.setattr(pf, "helper_ready", lambda: True)
    monkeypatch.setattr(pf, "tree_is_trusted", lambda: False)
    out = with_package_path(CLI + ["setup"])
    assert out[0] == "env" and out[1].startswith("PYTHONPATH=")


def test_root_owned_install_runs_in_place(monkeypatch):
    monkeypatch.setattr(pf, "helper_ready", lambda: False)
    monkeypatch.setattr(pf, "tree_is_trusted", lambda: True)
    assert with_package_path(CLI + ["apply"])[0] == "env"


def test_editable_folder_is_refused_before_setup(untrusted):
    with pytest.raises(SetupNeeded):
        with_package_path(CLI + ["apply"])


def test_developers_can_opt_in(untrusted, monkeypatch):
    monkeypatch.setenv(privileges.ALLOW_TREE_ENV, "1")
    assert with_package_path(CLI + ["apply"])[0] == "env"


def test_developer_opt_in_beats_an_installed_helper(monkeypatch):
    monkeypatch.setattr(pf, "helper_ready", lambda: True)
    monkeypatch.setenv(privileges.ALLOW_TREE_ENV, "1")
    out = with_package_path(CLI + ["apply"])
    assert out[0] == "env" and str(pf.HELPER_PATH) not in out


def test_cli_prints_a_plain_message_when_refused(untrusted, monkeypatch, capsys):
    monkeypatch.setattr(privileges, "pkexec_available", lambda: True)
    monkeypatch.setattr(privileges, "is_root", lambda: False)
    monkeypatch.setattr(subprocess, "call", lambda *a, **k: pytest.fail("must not run"))
    assert privileges.run_privileged(CLI + ["apply"], gui=False) == 1
    assert "Set up" in capsys.readouterr().err


# ---------- what counts as root-owned ----------

def test_a_user_folder_is_not_trusted(tmp_path):
    assert not pf.root_owned_chain(tmp_path)


def test_a_missing_path_is_not_trusted(tmp_path):
    assert not pf.root_owned_chain(tmp_path / "nope" / "x")


# ---------- installing the copy ----------

@pytest.fixture
def sandbox(tmp_path, monkeypatch):
    monkeypatch.setattr(pf, "INSTALL_ROOT", tmp_path / "lib")
    monkeypatch.setattr(pf, "HELPER_PATH", tmp_path / "libexec" / "helper")
    monkeypatch.setattr(pf, "POLICY_PATH", tmp_path / "polkit" / "org.smartrouting.policy")
    monkeypatch.setattr(pf, "tree_is_trusted", lambda: False)
    return tmp_path


def names(results):
    return {r["name"]: r["status"] for r in results}


def test_install_puts_everything_in_place(sandbox):
    res = names(pf.install())
    assert res == {"program_files": "installed", "helper": "installed", "polkit_policy": "installed"}
    cur = pf.INSTALL_ROOT / "current"
    assert cur.is_symlink() and (cur / "smart_routing" / "cli.py").is_file()
    assert not list((cur / "smart_routing").rglob("__pycache__"))
    assert pf.HELPER_PATH.stat().st_mode & 0o777 == 0o755
    assert pf.state() == "current"


def test_install_twice_changes_nothing(sandbox):
    pf.install()
    assert set(names(pf.install()).values()) == {"unchanged"}


def test_preview_changes_nothing(sandbox):
    res = names(pf.install(dry_run=True))
    assert set(res.values()) == {"would-install"}
    assert not pf.INSTALL_ROOT.exists() and not pf.HELPER_PATH.exists()


def test_changed_code_is_noticed_and_replaced(sandbox, monkeypatch):
    pf.install()
    monkeypatch.setattr(pf, "tree_id", lambda: "9.9.9-newer")
    assert pf.state() == "outdated"
    assert names(pf.install())["program_files"] == "installed"
    assert pf.state() == "current"
    assert pf.installed_id() == "9.9.9-newer"


def test_only_the_last_two_copies_are_kept(sandbox, monkeypatch):
    for n in ("1", "2", "3"):
        monkeypatch.setattr(pf, "tree_id", lambda n=n: f"v{n}")
        pf.install()
    kept = sorted(p.name for p in (pf.INSTALL_ROOT / "releases").iterdir())
    assert kept == ["v2", "v3"]


def test_state_is_missing_before_setup(sandbox):
    assert pf.state() == "missing"


def test_state_is_managed_for_a_package(monkeypatch):
    monkeypatch.setattr(pf, "tree_is_trusted", lambda: True)
    assert pf.state() == "managed"
    assert names(pf.install())["program_files"] == "skipped"


# ---------- the helper and the policy ----------

def test_helper_refuses_other_commands(tmp_path):
    h = tmp_path / "helper"
    h.write_text(pf.HELPER_TEXT)
    for cmd in ("setup", "bash", "", "apply;id"):
        p = subprocess.run(["sh", str(h), cmd], capture_output=True, text=True)
        assert p.returncode == 2 and "not allowed" in p.stderr


def test_helper_text_is_valid_shell_and_isolated_python(tmp_path):
    h = tmp_path / "helper"
    h.write_text(pf.HELPER_TEXT)
    assert subprocess.run(["sh", "-n", str(h)]).returncode == 0
    assert "python3 -I" in pf.HELPER_TEXT
    # The real, fixed path (the suite redirects pf.INSTALL_ROOT to scratch space, but the text is built once).
    assert '"/usr/lib/smart-routing/current"' in pf.HELPER_TEXT


def test_every_helper_command_is_a_real_cli_command():
    from smart_routing.cli import build_parser

    parser = build_parser()
    for cmd in pf.HELPER_COMMANDS:
        assert parser.parse_args([cmd] + (["x", "on"] if cmd == "switch" else ["get"] if cmd == "weights" else
                                         ["start"] if cmd == "service" else ["check"] if cmd == "ipv6" else [])).cmd == cmd


def test_policy_names_the_helper_and_keeps_authorization():
    root = ET.fromstring(pf.POLICY_TEXT.split("?>", 1)[1].split("<!DOCTYPE", 1)[0] + pf.POLICY_TEXT.split("dtd\">", 1)[1])
    action = root.find("action")
    assert action.get("id") == "org.smartrouting.manage"
    path = [a.text for a in action.findall("annotate") if a.get("key") == "org.freedesktop.policykit.exec.path"]
    assert path == ["/usr/libexec/smart-routing/helper"]  # the real, fixed path polkit must name
    assert action.find("defaults/allow_active").text == "auth_admin_keep"
    assert action.find("defaults/allow_any").text == "auth_admin"


# ---------- Setup and removal ----------

def test_setup_installs_the_copy_first(sandbox, monkeypatch):
    monkeypatch.setattr(installer, "install_asset", lambda name, dry_run=False: {"status": "unchanged", "path": name})
    monkeypatch.setattr(installer, "patch_99_tun2socks", lambda dry_run=False: {"name": "dispatcher_99", "status": "unchanged"})
    res = installer.install_assets(dry_run=True, phone=False)
    assert [r.name for r in res][:3] == ["program_files", "helper", "polkit_policy"]
    launcher = [r for r in res if r.name == "cli_launcher"]
    assert launcher and launcher[0].status in {"would-install", "unchanged"}


def test_launcher_ignores_the_callers_python_settings(sandbox):
    text = installer.launcher_text()
    assert "PYTHONPATH" not in text and "python3 -I" in text
    assert str(pf.INSTALL_ROOT / "current") in text
    assert subprocess.run(["sh", "-n", "-c", text]).returncode == 0


def test_launcher_uses_a_root_owned_install_in_place(monkeypatch):
    monkeypatch.setattr(pf, "tree_is_trusted", lambda: True)
    assert str(pf.package_dir().parent) in installer.launcher_text()


def test_uninstall_removes_the_copy_last(sandbox, monkeypatch):
    pf.install()
    monkeypatch.setattr(installer, "OWNED_FILES", [pf.HELPER_PATH, pf.POLICY_PATH])
    monkeypatch.setattr(installer, "OWNED_DIRS", [])
    monkeypatch.setattr(installer, "PHONE_HOOK", sandbox / "no-hook")
    monkeypatch.setattr(installer, "SERVICE", sandbox / "no-service")
    monkeypatch.setattr(installer, "is_root", lambda: True)
    monkeypatch.setattr(installer, "_run", lambda cmd, check=False: type("P", (), {"returncode": 0, "stderr": ""})())
    import smart_routing.routing as routing
    monkeypatch.setattr(routing, "clear_all", lambda ip: {"ok": True})
    res = installer.uninstall()
    assert res["ok"]
    assert not pf.INSTALL_ROOT.exists() and not pf.HELPER_PATH.exists() and not pf.POLICY_PATH.exists()
    order = [r["name"] for r in res["results"]]
    assert order.index("program_files") > order.index("helper")
    assert order[-1] == "systemctl"


# ---------- status ----------

def test_status_and_check_report_the_state(sandbox, monkeypatch):
    from smart_routing import plain

    assert "not installed yet" in plain.describe_check({"dependencies": [], "files": [], "config_errors": [], "program_files": "missing"})
    assert "out of date" in plain.describe_check({"dependencies": [], "files": [], "config_errors": [], "program_files": "outdated"})
    assert "Everything looks fine" in plain.describe_check({"dependencies": [], "files": [], "config_errors": [], "program_files": "current"})
    assert "Everything looks fine" in plain.describe_check({"dependencies": [], "files": [], "config_errors": [], "program_files": "managed"})


def test_helper_really_runs_the_installed_copy(sandbox):
    """End to end: install into a sandbox, run the helper, see the installed code answer."""
    pf.install()
    real_root = "/usr/lib/smart-routing"
    helper = sandbox / "helper-under-test"
    helper.write_text(pf.HELPER_TEXT.replace(real_root, str(pf.INSTALL_ROOT)))
    weights = sandbox / "weights"
    weights.write_text("eno1 3\n")
    env = {"PATH": os.environ["PATH"], "PYTHONPATH": "/nonexistent-should-be-ignored"}
    p = subprocess.run(["sh", str(helper), "weights", "get", "--weights", str(weights)],
                       capture_output=True, text=True, env=env)
    assert p.returncode == 0, p.stderr
    assert '"eno1": 3' in p.stdout
    # Prove the code came from the installed copy: change it and see the change.
    cli = pf.INSTALL_ROOT / "current" / "smart_routing" / "cli.py"
    cli.write_text(cli.read_text() + "\nraise SystemExit('from the installed copy')\n")
    p = subprocess.run(["sh", str(helper), "weights", "get"], capture_output=True, text=True, env=env)
    assert "from the installed copy" in p.stderr or "from the installed copy" in p.stdout
