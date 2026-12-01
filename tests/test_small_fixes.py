import pytest

from smart_routing import cli, discovery
from smart_routing.models import InterfaceInfo


def test_iface_up_needs_only_link_state():
    infos = [
        InterfaceInfo(name="a", state="UP", ipv4=[]),
        InterfaceInfo(name="b", state="DOWN", ipv4=["10.0.0.2"]),
        InterfaceInfo(name="c", state="UNKNOWN", ipv4=[]),
    ]
    assert discovery.iface_up("a", infos)
    assert not discovery.iface_up("b", infos)
    assert discovery.iface_up("c", infos)
    assert not discovery.iface_up("missing", infos)


def test_iface_up_with_empty_list_does_not_rescan(monkeypatch):
    monkeypatch.setattr(discovery, "get_interfaces", lambda: pytest.fail("should not rescan"))
    assert discovery.iface_up("a", []) is False


@pytest.mark.parametrize("value", ["abc", "-1", "1.5", "", "99"])
def test_weights_set_rejects_bad_numbers_without_escalating(tmp_path, monkeypatch, capsys, value):
    monkeypatch.setattr(cli, "run_privileged", lambda *a, **k: pytest.fail("must not ask for a password"))
    rc = cli.main(["--weights", str(tmp_path / "w"), "weights", "set", "eno1", value])
    assert rc == 2
    assert capsys.readouterr().err.strip()


def test_weights_set_still_works(tmp_path, capsys):
    path = tmp_path / "w"
    assert cli.main(["--weights", str(path), "weights", "set", "eno1", "3"]) == 0
    assert "eno1 3" in path.read_text()
    assert cli.main(["--weights", str(path), "weights", "set", "eno1", "0"]) == 0
    assert "eno1 0" in path.read_text()
