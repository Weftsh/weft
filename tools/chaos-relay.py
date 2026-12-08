#!/usr/bin/env python3
"""A TCP relay the chaos suite cuts and heals (tools/chaos-test.sh, decision 0121).

    chaos-relay.py <listen port> <target port> <pid file>

Passes every connection to 127.0.0.1:<target port> until told otherwise:

- SIGUSR1: a partition. Connections already open stop passing bytes, and new ones are accepted and then held with
  nothing passed either way, as a network that drops packets looks to both ends: each side waits on its own time limit.
- SIGUSR2: healed. New connections pass again; those held through the partition stay held, never passing a byte or
  closing, as the far end has forgotten them by the time a partition heals. So each side must give up on them by
  its own time limits, as it must on a real network.

A server that is down (connections refused at once) is the relay stopped; started again, it passes.
"""

import os
import selectors
import signal
import socket
import sys

listen_port, target_port, pid_file = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
cut = False
held = []  # sockets accepted or open through a partition, kept open and silent until the relay stops
pairs = {}  # socket -> the socket it passes to

selector = selectors.DefaultSelector()
server = socket.create_server(("127.0.0.1", listen_port), reuse_port=False, backlog=512)
server.setblocking(False)
selector.register(server, selectors.EVENT_READ)


def close(sock):
    other = pairs.pop(sock, None)
    for s in (sock, other):
        if s is None:
            continue
        pairs.pop(s, None)
        try:
            selector.unregister(s)
        except (KeyError, ValueError):
            pass
        s.close()


def partition(*_):
    global cut
    cut = True
    for sock in list(pairs):
        try:
            selector.unregister(sock)
        except (KeyError, ValueError):
            pass
        held.append(sock)
    pairs.clear()


def heal(*_):
    global cut
    cut = False


signal.signal(signal.SIGUSR1, partition)
signal.signal(signal.SIGUSR2, heal)
signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
with open(pid_file + ".tmp", "w") as f:
    f.write(f"{os.getpid()}\n")
os.replace(pid_file + ".tmp", pid_file)

while True:
    try:
        events = selector.select()
    except InterruptedError:
        continue
    for key, _ in events:
        sock = key.fileobj
        if sock is server:
            try:
                client, _ = server.accept()
            except BlockingIOError:
                continue
            if cut:
                held.append(client)
                continue
            try:
                upstream = socket.create_connection(("127.0.0.1", target_port), timeout=5)
            except OSError:
                client.close()
                continue
            for s in (client, upstream):
                s.setblocking(False)
                selector.register(s, selectors.EVENT_READ)
            pairs[client], pairs[upstream] = upstream, client
            continue
        if sock not in pairs:
            continue
        try:
            data = sock.recv(65536)
        except (BlockingIOError, InterruptedError):
            continue
        except OSError:
            data = b""
        if not data:
            close(sock)
            continue
        try:
            pairs[sock].setblocking(True)
            pairs[sock].sendall(data)
            pairs[sock].setblocking(False)
        except (OSError, KeyError):
            close(sock)
