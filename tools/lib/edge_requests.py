#!/usr/bin/env python3
"""How each app was answered in every step of tools/e2e/edge.sh, and whether that is what must hold.

  python3 tools/lib/edge_requests.py <folder> <name>[=<app>]...

Reads <folder>/steps, a line for each step ("<milliseconds since 1970> <number>. <title>"), and <folder>/asked-<app>, a
line for each request as tools/e2e/ask.py writes it, each on a connection of its own. <name>=<app> is a name that shows
<app>'s page, such as its custom domain. Prints the table, then a line with WRONG for each name and step that was not asked
at all or had an answer that is not its own page. Exit 1 when there is one. A request that no answer came to at all is
counted as refused: the connection was, or its TLS, or nothing came in time.

Step 5 stops two servers, so an app may go unanswered there: the walk itself holds when each must be back. A request
still on its way as step 5 began was cut by it, and counts there.
"""

import sys

STOPS = "5."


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


def step_of(row, steps):
    """The title of the step a request belongs to, or None when it was asked before the first."""
    at, took, _ = row
    for title, begun, end in steps:
        if title.startswith(STOPS) and at < begun <= at + took:
            return title
    return next((title for title, begun, end in steps if begun <= at < end), None)


def refused(rows):
    """How many of the requests had no answer at all."""
    return sum(said.startswith("no answer") for _, _, said in rows)


def line_of(app, page, rows, begun):
    """The app's line of the table, and what it missed."""
    missed = [row for row in rows if not (row[2].startswith("200 ") and f"{page} v1" in row[2])]
    line = f"{app}: {len(rows) - len(missed)} of {len(rows)} answered 200 with its own page, {refused(rows)} refused"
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
    steps = steps_of(folder)
    requests = {app: asked(folder, app) for app in apps}
    wrong = []
    for title, begun, _ in steps:
        print(f"  {title}")
        everyone = []
        for app in apps:
            rows = [row for row in requests[app] if step_of(row, steps) == title]
            line, missed = line_of(app, pages[app], rows, begun)
            print(f"    {line}")
            everyone += rows
            if not rows:
                wrong.append(f"WRONG: {app} was not asked once in step {title}")
            elif missed and not title.startswith(STOPS):
                wrong.append(f"WRONG: {app} missed {len(missed)} of {len(rows)} requests in step {title}")
        slowest = max((took for _, took, _ in everyone), default=0)
        print(f"    in all: {len(everyone)} connections, {refused(everyone)} refused, the slowest request in {slowest} ms")
    print("\n".join(wrong or ["ok: every request that had to be answered was"]))
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
