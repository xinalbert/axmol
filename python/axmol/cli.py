"""Run AXMol command scripts and query help without a window."""

import sys

from ._native import _run_cli


def main() -> int:
    """Dispatch command-line arguments and return the AXMol exit status."""
    return _run_cli(sys.argv[1:])
