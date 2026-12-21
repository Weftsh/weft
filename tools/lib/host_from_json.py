#!/usr/bin/env python3
"""Print a project's free hostname from Weft JSON on stdin (decision 0195).

Heavy-suite scripts must not hardcode `<project>.weft.localhost`: free hosts are
`<project>-<scope>.<platform domain>` (and matching previews). Resolve them from
the control plane instead.

  weft --json projects get shop | python3 tools/lib/host_from_json.py
  weft --json projects list | python3 tools/lib/host_from_json.py --name shop
  weft --json deployments list shop | python3 tools/lib/host_from_json.py --branch feature

Prints the hostname only (no scheme or path). Exit 1 when nothing matches.
"""

from __future__ import annotations

import argparse
import json
import sys
from urllib.parse import urlparse


def hostname(url: str | None) -> str | None:
    if not url:
        return None
    host = urlparse(url).hostname
    return host or None


def from_project(doc: dict) -> str | None:
    return hostname(doc.get("url"))


def from_list(docs: list, name: str) -> str | None:
    for doc in docs:
        if doc.get("name") == name:
            return from_project(doc)
    return None


def from_deployments(docs: list, branch: str) -> str | None:
    for doc in docs:
        if doc.get("branch") == branch:
            return hostname(doc.get("url"))
    return None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--name", help="pick this project from a projects list")
    parser.add_argument("--branch", help="pick this branch from a deployments list")
    args = parser.parse_args()
    try:
        data = json.load(sys.stdin)
    except json.JSONDecodeError as error:
        print(f"host_from_json: invalid JSON: {error}", file=sys.stderr)
        return 1
    host = None
    if args.name is not None:
        if not isinstance(data, list):
            print("host_from_json: --name expects a JSON array", file=sys.stderr)
            return 1
        host = from_list(data, args.name)
    elif args.branch is not None:
        if not isinstance(data, list):
            print("host_from_json: --branch expects a JSON array", file=sys.stderr)
            return 1
        host = from_deployments(data, args.branch)
    elif isinstance(data, dict):
        host = from_project(data)
    else:
        print("host_from_json: expected a project object", file=sys.stderr)
        return 1
    if not host:
        print("host_from_json: no host in the JSON", file=sys.stderr)
        return 1
    print(host)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
