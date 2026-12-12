#!/usr/bin/env python3
import re
import sys
from pathlib import Path

MAX_VERSION_COMPONENT = (1 << 64) - 1
STABLE_TAG = re.compile(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\Z")


def valid_marker_contents(contents: bytes) -> bool:
    if contents.endswith(b"\n"):
        contents = contents[:-1]
    try:
        marker = contents.decode("ascii")
    except UnicodeDecodeError:
        return False
    if marker == "rolling":
        return True
    match = STABLE_TAG.fullmatch(marker)
    if match is None:
        return False
    try:
        return all(int(component) <= MAX_VERSION_COMPONENT for component in match.groups())
    except ValueError:
        return False


def main() -> int:
    if len(sys.argv) != 2:
        print("Usage: install_marker.py MARKER_FILE", file=sys.stderr)
        return 2
    try:
        contents = Path(sys.argv[1]).read_bytes()
    except OSError as error:
        print(f"Could not read SportUI ownership marker: {error}", file=sys.stderr)
        return 1
    if not valid_marker_contents(contents):
        print("SportUI ownership marker is invalid; refusing to overwrite the install.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
