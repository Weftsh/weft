#!/usr/bin/env python3
"""Print a project's free hostname from Weft JSON on stdin (decision 0195).

Heavy-suite scripts must not hardcode `<project>.weft.localhost`: free hosts are
`<project>-<scope>.<platform domain>` (and matching previews). Resolve them from
the control plane instead.

  weft --json projects get shop | python3 tools/lib/host_from_json.py
  weft --json projects list | python3 tools/lib/host_from_json.py --name shop
  weft --json deployments list shop | python3 tools/lib/host_from_json.py --branch feature
  weft --json projects list | python3 tools/lib/host_from_json.py --bare HOST

HOST is a host as it was before it had a scope: that of a project of the list, or of a branch's preview. A private
project's is the free host its visitors would ask for, which no JSON has.

Prints the hostname only (no scheme or path). Exit 1 when nothing matches.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from urllib.parse import urlparse

PLATFORM = "weft.localhost"
SCOPE_LEN = 8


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


def project_scope(id: str) -> str | None:
    """As `project_scope` in crates/domain/src/names.rs has it, for an id as long as the control plane makes them."""
    cleaned = re.sub("[^a-z0-9]", "", id.removeprefix("prj_").lower())
    return cleaned[:SCOPE_LEN] if len(cleaned) >= SCOPE_LEN else None


def from_bare(docs: list, bare: str) -> str | None:
    label, _, domain = bare.partition(".")
    branch, _, name = label.rpartition("--")
    if domain != (f"preview.{PLATFORM}" if branch else PLATFORM):
        return None
    doc = next((doc for doc in docs if doc.get("name") == name), None)
    if doc is None:
        return None
    if not branch and not doc.get("private"):
        return from_project(doc)
    scope = project_scope(doc["id"])
    return f"{label}-{scope}.{domain}" if scope else None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--name", help="pick this project from a projects list")
    parser.add_argument("--branch", help="pick this branch from a deployments list")
    parser.add_argument("--bare", help="give this host its scope, from a projects list")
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
    elif args.bare is not None:
        if not isinstance(data, list):
            print("host_from_json: --bare expects a JSON array", file=sys.stderr)
            return 1
        host = from_bare(data, args.bare)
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
