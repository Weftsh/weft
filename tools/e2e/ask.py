#!/usr/bin/env python3
"""A visitor who asks a page again and again, each time whether or not the last was answered, and what they were told.

  ask.py <http://address:port/path> <host> <seconds between> <file> [<ca.pem> [<address to ask from>]]

With https:// the server is asked for <host>'s certificate, which <ca.pem> must have signed. With `dns` as the address
it is asked where Weft's own name server (127.0.0.1:5353) says <host> is, looked up again once that answer has run out,
as a visitor's resolver does.

Asks until it is sent SIGTERM (or SIGINT), writing a line for each answer to <file>: when it asked, in milliseconds
since 1970, how long the answer took, its status and the first line of its body. Then prints each run of the same
answer, in the order they were asked: how many, from when to when, and what they said.
"""
import http.client
import signal
import socket
import ssl
import sys
import threading
import time
from urllib.parse import urlsplit

url, host, every, path = sys.argv[1], sys.argv[2], float(sys.argv[3]), sys.argv[4]
ca, source = (sys.argv[5:] + [None, None])[:2]
to = urlsplit(url)
tls = ssl.create_default_context(cafile=ca) if to.scheme == "https" else None
answers, held, stop = [], threading.Lock(), threading.Event()
for sent in (signal.SIGTERM, signal.SIGINT):
    signal.signal(sent, lambda *_: stop.set())


class Resolver:
    """Where <host> is: the first address Weft's name server gave, kept for as long as it said."""

    until, address, looking = 0.0, None, threading.Lock()

    def now(self):
        with self.looking:
            if time.time() >= self.until:
                self.look()
            return self.address

    def look(self):
        name = b"".join(bytes([len(label)]) + label.encode() for label in host.split(".")) + b"\0"
        question = b"\0\1\1\0\0\1\0\0\0\0\0\0" + name + b"\0\1\0\1"
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as resolver:
            resolver.settimeout(5)
            # Again when nothing answers, as a visitor's resolver does: a datagram may be lost.
            for last in (False, False, True):
                resolver.sendto(question, ("127.0.0.1", 5353))
                try:
                    answer = resolver.recv(1500)
                    break
                except TimeoutError:
                    if last:
                        raise
        # After the question: a name, which is a pointer of two bytes, A, IN, how long to keep it, four, and the address.
        record = answer[len(question):len(question) + 16]
        if answer[6:8] == b"\0\0" or record[2:6] != b"\0\1\0\1":
            raise OSError(f"{host} has no address")
        self.until = time.time() + int.from_bytes(record[6:10], "big")
        self.address = socket.inet_ntoa(record[12:16])


resolver = Resolver()


class Connection(http.client.HTTPConnection):
    """To the address in the URL, in TLS for <host>, whatever the address."""

    default_port = 443 if tls else 80

    def connect(self):
        self.sock = socket.create_connection((self.host, self.port), self.timeout, source and (source, 0))
        if tls:
            self.sock = tls.wrap_socket(self.sock, server_hostname=host)


def ask():
    asked = time.time()
    try:
        at = resolver.now() if to.hostname == "dns" else to.hostname
        connection = Connection(at, to.port, timeout=30)
        connection.request("GET", to.path or "/", headers={"host": host})
        answer = connection.getresponse()
        said = answer.read(400).decode("utf-8", "replace").strip().split("\n")[0][:120]
        told = f"{answer.status} {said}"
        connection.close()
    except OSError as error:
        told = f"no answer: {error}"
    except http.client.HTTPException as error:
        told = f"no answer: {error!r}"
    with held:
        answers.append((asked, time.time() - asked, told))


asking, due = [], time.time()
while not stop.is_set():
    thread = threading.Thread(target=ask)
    thread.start()
    asking.append(thread)
    due += every
    stop.wait(max(0, due - time.time()))
for thread in asking:
    thread.join()
answers.sort()
with open(path, "w", encoding="utf-8") as file:
    for asked, took, told in answers:
        file.write(f"{asked * 1000:.0f} {took * 1000:.0f} {told}\n")
runs = []
for asked, took, told in answers:
    if runs and runs[-1][0] == told:
        runs[-1][1] += 1
        runs[-1][3] = asked
        runs[-1][4] = max(runs[-1][4], took)
    else:
        runs.append([told, 1, asked, asked, took])
start = answers[0][0] if answers else 0
for told, count, first, last, longest in runs:
    print(f"  {count:5} x {told}   ({first - start:.1f} s to {last - start:.1f} s, the slowest {longest * 1000:.0f} ms)")
print(f"  {len(answers)} asked, {sum(told.startswith('200 ') for *_, told in answers)} answered 200")
