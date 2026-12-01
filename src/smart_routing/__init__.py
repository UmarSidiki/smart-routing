"""Smart Routing - dynamic multi-WAN per-connection load balancing manager."""
# The version comes first: modules imported below read it.
__version__ = "0.2.0"

from .status import get_status_data  # noqa: E402

__all__ = ["__version__", "get_status_data"]
