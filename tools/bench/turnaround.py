#!/usr/bin/env python3
"""How long the e2e stack (docs/e2e.md) takes to do what a person asks, timed from the outside.

  turnaround.py deploy PROJECT TEXT [PATH]      `weft deploy`, until srv_a's router answers PATH with TEXT
  turnaround.py switch PROJECT TEXT -- ARGS...  `weft ARGS` (a promote, a rollback), until the router answers TEXT
  turnaround.py call PROJECT TEXT -- deploy     the same call over HTTP, for its `Server-Timing`, until the router answers
                                                TEXT; or `promote ID`, or `rollback`
  turnaround.py logs PROJECT PATH               a request through the router, until `weft logs` has its line

The router is asked for the address the control plane says PROJECT has. The CLI is $W (`source tools/e2e/env.sh` sets it;
export it too), with the token from the environment, WEFT_TOKEN. A `call` is made as the CLI makes it, or, with SESSION the
value of a browser's `weft_session` cookie, as the dashboard does, with an `Idempotency-Key`. ROUTER is another server's router, `http://127.0.0.2:8080`
for srv_b's, and LIMIT how many seconds to wait before giving up: 120 for a deploy, 30 for the others.
"""

import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
from urllib.parse import urlparse

W = os.environ["W"]
ROUTER = os.environ.get("ROUTER", "http://127.0.0.1:8080")

PATHS = {"deploy": "deployments", "promote": "deployments/{}/promote", "rollback": "rollback"}


def weft(*args):
    return subprocess.run([W, *args], capture_output=True, text=True)


def address(project):
    found = weft("--json", "projects", "get", project)
    if found.returncode != 0:
        sys.exit(f"no address for {project}: {found.stderr.strip()}")
    return urlparse(json.loads(found.stdout)["url"]).hostname


def ask(host, path):
    """What the router answers, for people, and the page when it is one."""
    request = urllib.request.Request(ROUTER + path, headers={"Host": host})
    try:
        with urllib.request.urlopen(request, timeout=5) as answer:
            return f"{answer.status} at {host}", answer.read().decode(errors="replace")
    except urllib.error.HTTPError as error:
        return f"{error.code} at {host}", ""
    except OSError as error:
        return f"no answer at {host} ({error})", ""


def until(started, done, limit):
    """When `done` was, looked at once at least; nothing when it was not before the limit."""
    limit = float(os.environ.get("LIMIT", limit))
    while not done():
        if time.time() - started > limit:
            return None
        time.sleep(0.005)
    return round(time.time() - started, 3)


def served(started, host, path, text, limit):
    """Whether the router answers `path` with `text` before the limit, and the words for it."""
    last = None

    def done():
        nonlocal last
        last, page = ask(host, path)
        return text in page

    took = until(started, done, limit)
    if took is None:
        return False, f"gave up on {text!r}, the last answer {last}"
    return True, f"served at {took} s"


def deploy(project, text, path="/"):
    host = address(project)
    started = time.time()
    weft("deploy", project)
    called = round(time.time() - started, 3)
    statuses = {}

    def finished():
        status = json.loads(weft("deployments", "list", project, "--json").stdout)[0]["status"]
        statuses.setdefault(status, round(time.time() - started, 3))
        return status in ("ready", "failed")

    until(started, finished, 120)
    well, said = served(started, host, path, text, 120)
    print(f"deploy {project}: answered in {called} s, statuses {statuses}, {said}")
    return well


def switch(project, text, args):
    host = address(project)
    started = time.time()
    called = weft(*args)
    took = round(time.time() - started, 3)
    well, said = served(started, host, "/", text, 30)
    print(f"{' '.join(args)}: answered in {took} s, {said} {called.stderr.strip()[:80]}")
    return well


def call(project, text, action, *deployment):
    """The call `weft ACTION` or the dashboard makes, whose answer says how long the control plane took over it."""
    host = address(project)
    base = os.environ.get("WEFT_API_URL", "http://127.0.0.1:4700")
    url = f"{base}/v1/projects/{project}/{PATHS[action].format(*deployment)}"
    headers = {"Content-Type": "application/json"}
    if session := os.environ.get("SESSION"):
        headers |= {"Cookie": f"weft_session={session}", "Origin": base, "Idempotency-Key": str(uuid.uuid4())}
    else:
        headers["Authorization"] = f"Bearer {os.environ['WEFT_TOKEN']}"
    started = time.time()
    try:
        with urllib.request.urlopen(urllib.request.Request(url, b"{}", headers), timeout=60) as answer:
            timing = answer.headers["Server-Timing"]
    except urllib.error.HTTPError as error:
        print(f"{action} {project}: refused with {error.code}: {error.read().decode(errors='replace')[:200]}")
        return False
    took = round(time.time() - started, 3)
    well, said = served(started, host, "/", text, 120 if action == "deploy" else 30)
    print(f"{action} {project}: answered in {took} s ({timing}), {said}")
    return well


def logs(project, path):
    host = address(project)
    mark = uuid.uuid4().hex[:12]
    started = time.time()
    last, _ = ask(host, f"{path}?mark={mark}")
    arrived = until(started, lambda: mark in weft("logs", project).stdout, 30)
    if arrived is None:
        print(f"logs {project}: gave up on a request's line at the control plane, the router's answer {last}")
        return False
    print(f"logs {project}: a request's line at the control plane after {arrived} s")
    return True


def main(argv):
    if argv[:1] == ["deploy"] and len(argv) in (3, 4):
        well = deploy(*argv[1:])
    elif argv[:1] == ["switch"] and len(argv) > 4 and argv[3] == "--":
        well = switch(argv[1], argv[2], argv[4:])
    elif argv[:1] == ["call"] and [*argv[3:5], len(argv)] in [["--", a, 5 + PATHS[a].count("{}")] for a in PATHS]:
        well = call(argv[1], argv[2], *argv[4:])
    elif argv[:1] == ["logs"] and len(argv) == 3:
        well = logs(*argv[1:])
    else:
        print(__doc__, file=sys.stderr)
        return 2
    return 0 if well else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
