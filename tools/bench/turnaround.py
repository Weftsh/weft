#!/usr/bin/env python3
"""How long the e2e stack (docs/e2e.md) takes to do what a person asks, timed from the outside.

  turnaround.py deploy PROJECT HOST TEXT [PATH]   `weft deploy`, until srv_a's router answers PATH with TEXT
  turnaround.py switch HOST TEXT -- ARGS...       `weft ARGS` (a promote, a rollback), until the router answers TEXT
  turnaround.py logs PROJECT HOST PATH            a request through the router, until `weft logs` has its line

The CLI is $W (`source tools/e2e/env.sh` sets it; export it too), with the operator's token from the environment.
ROUTER is another server's router, `http://127.0.0.2:8080` for srv_b's.
"""

import json
import os
import subprocess
import sys
import time
import urllib.request
import uuid

W = os.environ["W"]
ROUTER = os.environ.get("ROUTER", "http://127.0.0.1:8080")


def weft(*args):
    return subprocess.run([W, *args], capture_output=True, text=True)


def answers(host, path, text):
    request = urllib.request.Request(ROUTER + path, headers={"Host": host})
    try:
        return text in urllib.request.urlopen(request, timeout=5).read().decode(errors="replace")
    except OSError:
        return False


def until(started, done, limit=120):
    while time.time() - started < limit:
        if done():
            return round(time.time() - started, 3)
        time.sleep(0.005)
    return None


def deploy(project, host, text, path="/"):
    started = time.time()
    weft("deploy", project)
    called = round(time.time() - started, 3)
    statuses = {}

    def finished():
        status = json.loads(weft("deployments", "list", project, "--json").stdout)[0]["status"]
        statuses.setdefault(status, round(time.time() - started, 3))
        return status in ("ready", "failed")

    until(started, finished)
    served = until(started, lambda: answers(host, path, text))
    print(f"deploy {project}: answered in {called} s, statuses {statuses}, served at {served} s")


def switch(host, text, args):
    started = time.time()
    called = weft(*args)
    took = round(time.time() - started, 3)
    served = until(started, lambda: answers(host, "/", text), limit=30)
    print(f"{' '.join(args)}: answered in {took} s, served at {served} s {called.stderr.strip()[:80]}")


def logs(project, host, path):
    mark = uuid.uuid4().hex[:12]
    started = time.time()
    answers(host, f"{path}?mark={mark}", "")
    arrived = until(started, lambda: mark in weft("logs", project).stdout, limit=30)
    print(f"logs {project}: a request's line at the control plane after {arrived} s")


def main(argv):
    if argv[:1] == ["deploy"] and len(argv) in (4, 5):
        deploy(*argv[1:])
    elif argv[:1] == ["switch"] and len(argv) > 4 and argv[3] == "--":
        switch(argv[1], argv[2], argv[4:])
    elif argv[:1] == ["logs"] and len(argv) == 4:
        logs(*argv[1:])
    else:
        print(__doc__, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
