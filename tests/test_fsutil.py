"""One safe way to write a file, and one way to install a system file."""
import os

from smart_routing import fsutil, program_files, systemd_nm


def test_text_and_bytes_are_written_with_the_given_permissions(tmp_path):
    fsutil.atomic_write(tmp_path / "a", "hello\n", 0o640)
    fsutil.atomic_write(tmp_path / "b", b"\x00\x01", 0o755)
    assert (tmp_path / "a").read_text() == "hello\n" and (tmp_path / "a").stat().st_mode & 0o777 == 0o640
    assert (tmp_path / "b").read_bytes() == b"\x00\x01" and (tmp_path / "b").stat().st_mode & 0o777 == 0o755


def test_it_replaces_in_one_step_and_leaves_no_temporary_file(tmp_path):
    f = tmp_path / "x"
    f.write_text("old")
    fsutil.atomic_write(f, "new")
    assert f.read_text() == "new" and os.listdir(tmp_path) == ["x"]


def test_a_failed_write_keeps_the_old_file(tmp_path, monkeypatch):
    f = tmp_path / "x"
    f.write_text("precious")

    def boom(*a, **k):
        raise OSError("disk full")

    monkeypatch.setattr(fsutil.os, "chmod", boom)
    try:
        fsutil.atomic_write(f, "half")
    except OSError:
        pass
    assert f.read_text() == "precious"


def test_install_bytes_is_unchanged_then_backs_up_then_replaces(tmp_path):
    dst = tmp_path / "etc" / "thing"
    r = systemd_nm.install_bytes(dst, b"v1", 0o644, "thing")
    assert r["status"] == "installed" and r["backup"] is None and dst.read_bytes() == b"v1"
    assert systemd_nm.install_bytes(dst, b"v1", 0o644, "thing")["status"] == "unchanged"
    r = systemd_nm.install_bytes(dst, b"v2", 0o644, "thing")
    assert r["status"] == "installed" and open(r["backup"], "rb").read() == b"v1" and dst.read_bytes() == b"v2"


def test_a_changed_mode_alone_counts_as_a_change(tmp_path):
    dst = tmp_path / "thing"
    systemd_nm.install_bytes(dst, b"x", 0o644, "thing")
    assert systemd_nm.install_bytes(dst, b"x", 0o755, "thing")["status"] == "installed"


def test_preview_changes_nothing(tmp_path):
    dst = tmp_path / "thing"
    assert systemd_nm.install_bytes(dst, b"x", 0o644, "thing", dry_run=True)["status"] == "would-install"
    assert not dst.exists()


def test_the_helper_and_policy_use_the_same_routine():
    import inspect

    src = inspect.getsource(program_files.install)
    assert "install_bytes" in src and not hasattr(program_files, "_install_text")


def test_the_code_fingerprint_is_worked_out_once():
    program_files.tree_id.cache_clear()
    first = program_files.tree_id()
    assert program_files.tree_id() == first
    assert program_files.tree_id.cache_info().hits >= 1
