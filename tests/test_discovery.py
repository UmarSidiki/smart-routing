from smart_routing.discovery import is_candidate_iface


def test_candidate_iface_patterns():
    assert is_candidate_iface("eno1")
    assert is_candidate_iface("enp5s0f3u1")
    assert is_candidate_iface("usb0")
    assert is_candidate_iface("wlan0")
    assert not is_candidate_iface("tun0")
    assert not is_candidate_iface("lo")
