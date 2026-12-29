#!/usr/bin/env python3
"""How each app was answered in every step of tools/e2e/edge.sh, and whether that is what must hold.

  python3 tools/lib/edge_requests.py <folder> <name>[=<app>]...

Reads <folder>/steps, a line for each step ("<milliseconds since 1970> <number>. <title>"), and <folder>/asked-<app>, a
line for each request as tools/e2e/ask.py writes it, each on a connection of its own. <name>=<app> is a name that shows
<app>'s page, such as its custom domain. Prints the table, then a line with WRONG for each name and step that was not asked
at all or had an answer that is not its own page. Exit 1 when there is one. A request that no answer came to at all is
counted as refused: the connection was, or its TLS, or nothing came in time.

A connection is held by the server it was opened to, so one that is open as the edge address moves to another is reset by
that one, which knows nothing of it. No router can prevent that. Such a request is counted in the table and is not WRONG:
asked before the move, not over by then, and told of a reset, which is all that a move does to it. When the address moved
is in <folder>/routes, a line each time tools/e2e/cloud.mjs led it to a server ("<milliseconds since 1970> <server>").
Without that file no request is left out so.

Step 5 stops two servers, so an app may go unanswered there: the walk itself holds when each must be back. A request
still on its way as step 5 began was cut by it, and counts there.
"""

import sys

STOPS = "5."
RESET = "no answer: [Errno 104] Connection reset by peer"


def steps_of(folder):
    """Each step's title, when it began and when the next one did."""
    with open(f"{folder}/steps", encoding="utf-8") as file:
        begun = [(int(at), title.strip()) for at, title in (line.split(" ", 1) for line in file)]
    ends = [at for at, _ in begun[1:]] + [float("inf")]
    return [(title, at, end) for (at, title), end in zip(begun, ends)]


def asked(folder, app):
    """Each request: when it was asked, how long it took and what it was told. Nothing when the visitor left no file."""
    try:
        with open(f"{folder}/asked-{app}", encoding="utf-8") as file:
            rows = [line.rstrip("\n").split(" ", 2) for line in file]
    except FileNotFoundError:
        return []
    return [(int(at), int(took), said) for at, took, said in rows]


def moves_of(folder):
    """When the edge address was led to another server than it was before."""
    try:
        with open(f"{folder}/routes", encoding="utf-8") as file:
            led = [line.split() for line in file]
    except FileNotFoundError:
        return []
    return [int(at) for (_, before), (at, server) in zip(led, led[1:]) if server != before]


def was_cut(row, moves):
    """Whether the request's connection was open as the address moved, and reset for it."""
    at, took, said = row
    return said == RESET and any(at < moved <= at + took for moved in moves)


def step_of(row, steps):
    """The title of the step a request belongs to, or None when it was asked before the first."""
    at, took, _ = row
    for title, begun, end in steps:
        if title.startswith(STOPS) and at < begun <= at + took:
            return title
    return next((title for title, begun, end in steps if begun <= at < end), None)


def refused(rows, moves):
    """How many of the requests had no answer at all, and how many of those the address's move cut."""
    cut = sum(was_cut(row, moves) for row in rows)
    said = f"{sum(said.startswith('no answer') for _, _, said in rows)} refused"
    return f"{said} ({cut} cut as the address moved)" if cut else said


def line_of(app, page, rows, begun, moves):
    """The app's line of the table, and what it missed: not what the address's move cut."""
    others = [row for row in rows if not (row[2].startswith("200 ") and f"{page} v1" in row[2])]
    missed = [row for row in others if not was_cut(row, moves)]
    line = f"{app}: {len(rows) - len(others)} of {len(rows)} answered 200 with its own page, {refused(rows, moves)}"
    if rows:
        line += f", the slowest in {max(took for _, took, _ in rows)} ms"
    if missed:
        after = [at for at, _, _ in rows if at > missed[-1][0]]
        until = f"to {(after[0] - begun) / 1000:.0f} s" if after else "to its end"
        said = "; ".join(sorted({said for _, _, said in missed}))
        line += f"; not from {max(0, missed[0][0] - begun) / 1000:.0f} s {until}: {said}"
    return line, missed


def main() -> int:
    folder, *names = sys.argv[1:]
    pages = {name: page or name for name, _, page in (given.partition("=") for given in names)}
    apps = list(pages)
    steps, moves = steps_of(folder), moves_of(folder)
    requests = {app: asked(folder, app) for app in apps}
    wrong = []
    for title, begun, _ in steps:
        print(f"  {title}")
        everyone = []
        for app in apps:
            rows = [row for row in requests[app] if step_of(row, steps) == title]
            line, missed = line_of(app, pages[app], rows, begun, moves)
            print(f"    {line}")
            everyone += rows
            if not rows:
                wrong.append(f"WRONG: {app} was not asked once in step {title}")
            elif missed and not title.startswith(STOPS):
                wrong.append(f"WRONG: {app} missed {len(missed)} of {len(rows)} requests in step {title}")
        slowest = max((took for _, took, _ in everyone), default=0)
        print(f"    in all: {len(everyone)} connections, {refused(everyone, moves)}, the slowest request in {slowest} ms")
    print("\n".join(wrong or ["ok: every request that had to be answered was"]))
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
