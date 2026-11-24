from smart_routing.status import get_status_data


def test_get_status_data_shape(tmp_path):
    cfg_file = tmp_path / "config.env"
    cfg_file.write_text('PROXY_MODE="off"\n')
    weights_file = tmp_path / "weights"

    data = get_status_data(config_file=cfg_file, weights_file=weights_file)
    assert isinstance(data, dict)
    expected_keys = {
        "tun2socks",
        "config",
        "plan",
        "default_routes",
        "proxy_route",
        "proxy_mode",
        "enabled",
        "ipv6_risk",
    }
    assert expected_keys.issubset(data.keys())
    assert data["proxy_mode"] == "off"
    assert "uplinks" in data["plan"]
