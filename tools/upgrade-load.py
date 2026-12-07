"""Visitors on Weft's apps for the upgrade test (tools/upgrade-test.sh): each asks the router on 127.0.0.1:<port> for
one of the apps by its host name, a new connection each time, as a stream of browsers would, until the stop file
appears. A visitor counts as answered only by a 200 whose body holds the word the app's answers hold; anything else
(an error, a refused or dropped connection, a timeout, another app's answer) is written down with when it happened.

    python3 tools/upgrade-load.py <port> <stop file> <out.json> <host>=<word>...

<out.json> is rewritten every second: {"answered": {host: count}, "failed": [[unix time, host, what], ...]}.
"""

import http.client
import json
import os
import sys
import threading
import time

port, stop, out = int(sys.argv[1]), sys.argv[2], sys.argv[3]
apps = [tuple(arg.split("=", 1)) for arg in sys.argv[4:]]
answered = {host: 0 for host, _ in apps}
failed = []
lock = threading.Lock()


def visitor(n):
    i = n
    while not os.path.exists(stop):
        host, word = apps[i % len(apps)]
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
            if what is None:
                answered[host] += 1
            else:
                failed.append([round(time.time(), 3), host, what])


def write():
    with lock:
        state = {"answered": dict(answered), "failed": list(failed)}
    with open(out + ".partial", "w") as f:
        json.dump(state, f)
    os.replace(out + ".partial", out)


visitors = [threading.Thread(target=visitor, args=(n,)) for n in range(4)]
for v in visitors:
    v.start()
while not os.path.exists(stop):
    write()
    time.sleep(1)
for v in visitors:
    v.join()
write()
