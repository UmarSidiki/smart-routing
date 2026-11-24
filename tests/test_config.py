from smart_routing.config import Tun2SocksConfig, load_weights, save_weights
from pathlib import Path


def test_tun2socks_config_roundtrip(tmp_path: Path):
    p = tmp_path / "config.env"
    p.write_text('PROXY_IP="1.2.3.4"\nPROXY_PORT="1080"\nPROXY_TYPE="socks5"\nTUN_INTERFACE="tun0"\n')
    cfg = Tun2SocksConfig.load(p)
    assert cfg.proxy_ip == "1.2.3.4"
    assert cfg.proxy_port == "1080"
    assert cfg.tun_interface == "tun0"
    assert cfg.validate() == []
    out = tmp_path / "out.env"
    cfg.save(out)
    cfg2 = Tun2SocksConfig.load(out)
    assert cfg2.proxy_ip == cfg.proxy_ip


def test_weights_roundtrip(tmp_path: Path):
    p = tmp_path / "weights"
    save_weights({"enp5s0f3u1": 3, "tun0": 2}, p)
    w = load_weights(p)
    assert w["enp5s0f3u1"] == 3
    assert w["tun0"] == 2
