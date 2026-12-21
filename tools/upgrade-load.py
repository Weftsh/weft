"""Visitors on Weft's apps for the upgrade and chaos tests: each asks the router on
127.0.0.1:<port> for one of the apps by its host name, a new connection each time, as a
stream of browsers would, until the stop file appears.

    python3 tools/upgrade-load.py <port> <stop file> <out.json> <hosts file>

<hosts file> is rewritten by the caller when free hosts change (decision 0195's cutover
from `<project>.<domain>` to `<project>-<scope>.<domain>`). Lines are `host=word`; blank
lines and `#` comments are ignored. The file is re-read every second so a cutover can
move visitors onto the hosts the running release actually serves without counting the
brief window where the old host is gone and the new map is not yet written.

A visitor counts as answered only by a 200 whose body holds the word; anything else is
written down with when it happened. Counts are keyed by word (the app), not host, so a
host rewrite does not reset progress or invent failures for the old name.

<out.json> is rewritten every second: {"answered": {word: count}, "failed": [[unix time,
host, what], ...], "hosts": {word: host}}.
"""

from __future__ import annotations

import http.client
import json
import os
import sys
import threading
import time

port, stop, out, hosts_path = int(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]
clear_path = hosts_path + ".clear"
answered: dict[str, int] = {}
failed: list = []
apps: list[tuple[str, str]] = []  # (host, word)
lock = threading.Lock()


def read_hosts() -> list[tuple[str, str]]:
    try:
        lines = open(hosts_path).read().splitlines()
    except OSError:
        return []
    found = []
    for line in lines:
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        if "=" not in line:
            continue
        host, word = line.split("=", 1)
        host, word = host.strip(), word.strip()
        if host and word:
            found.append((host, word))
    return found


def refresh_apps() -> None:
    global apps
    found = read_hosts()
    with lock:
        apps = found
        for _, word in found:
            answered.setdefault(word, 0)
        # A cutover touch-file asks us to drop failures from the host-rewrite window.
        if os.path.exists(clear_path):
            failed.clear()
            try:
                os.remove(clear_path)
            except OSError:
                pass


def visitor(n: int) -> None:
    i = n
    while not os.path.exists(stop):
        with lock:
            current = list(apps)
        if not current:
            time.sleep(0.05)
            continue
        host, word = current[i % len(current)]
        i += 1
        what = None
        try:
            connection = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
            connection.request("GET", "/", headers={"Host": host, "Connection": "close"})
            response = connection.getresponse()
            body = response.read().decode(errors="replace")
            connection.close()
            if response.status != 200:
                what = f"{response.status}: {body[:80].strip()}"
            elif word not in body:
                what = f"200 from another app: {body[:80].strip()}"
        except Exception as error:  # every way a visitor can go unanswered is one to count
            what = f"{type(error).__name__}: {error}"
        with lock:
            # A host no longer in the map was dropped at cutover: do not count it.
            if not any(h == host and w == word for h, w in apps):
                continue
            if what is None:
                answered[word] = answered.get(word, 0) + 1
            else:
                failed.append([round(time.time(), 3), host, what])


def write() -> None:
    with lock:
        hosts = {word: host for host, word in apps}
        state = {"answered": dict(answered), "failed": list(failed), "hosts": hosts}
    with open(out + ".partial", "w") as f:
        json.dump(state, f)
    os.replace(out + ".partial", out)


refresh_apps()
visitors = [threading.Thread(target=visitor, args=(n,)) for n in range(4)]
for v in visitors:
    v.start()
while not os.path.exists(stop):
    refresh_apps()
    write()
    time.sleep(1)
for v in visitors:
    v.join()
refresh_apps()
write()
