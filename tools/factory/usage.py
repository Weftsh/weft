#!/usr/bin/env python3
"""Says how many tokens this run of the factory used, and keeps that where FACTORY_USAGE_REPO says.

  usage.py

A hook runs it whenever a run ends (.claude/settings.json). In a session with more than one repository no hook runs:
there the agent runs it, last of all (docs/working/factory.md). Again is no harm: a session has one record, the newest,
unless that one lost a part of the transcript.

It prints one line of JSON:
  session        the cloud session
  role           the agent of docs/working/factory.md that the first message starts with: "You are the <role>"
  worked_on      what started the run, what claim.py answered "mine" for, and the pull requests it opened
  start, end     the first and the last moment in its transcripts
  turns          the answers of a model, those of the agents it started counted too
  models         for each model its input, output, cache_write and cache_read tokens
  damaged_lines  lines of the transcripts that could not be read, so the counts may be too low
What it cannot tell is "not known", never 0. There are only numbers, ids and names of models in it, never what was said.

FACTORY_USAGE_REPO is the private repository, as owner/name, that keeps the line as usage/<session>.json. Without it the
line is only printed. When it could not be kept, the reason follows on standard error. The exit code is always 0.
It does nothing at all unless CLAUDE_CODE_REMOTE is "true" and FACTORY_ACCOUNT is set, which is so only in the factory.
Run it from main (docs/working/factory.md). It needs `gh`, and no other file of the repository.
"""

# Why it is as it is: docs/decisions/0249-what-a-factory-run-used.md.

import argparse
import base64
import json
import os
import pathlib
import re
import subprocess
import sys
import time
from datetime import datetime, timezone

UNKNOWN = "not known"
# The table "The agents" in docs/working/factory.md. A test holds the two to each other.
ROLES = [
    *("planner", "design explorer", "issue checker", "coordinator", "builder", "QA tester", "reviewer", "fixer"),
    *("merger", "deploy watcher", "releaser", "release watcher", "PostHog fixes", "gardener", "questions"),
    *("scoreboard", "inbox watcher"),
]
COUNTS = {
    "input": "input_tokens",
    "output": "output_tokens",
    "cache_write": "cache_creation_input_tokens",
    "cache_read": "cache_read_input_tokens",
}
NAME = r"[\w.-]+/[\w.-]+"
# Seconds for all that is asked of GitHub. The hook's own time limit is above it.
LIMIT = 28


class NotKept(Exception):
    """Why the record is nowhere but in what was printed. It never holds what GitHub or a transcript said."""


def typed(value, kind):
    """The value if it is a `kind`, else an empty one: a damaged transcript may hold anything anywhere."""
    return value if isinstance(value, kind) else kind()


def text(content):
    if isinstance(content, str):
        return content
    return "\n".join(typed(typed(block, dict).get("text"), str) for block in typed(content, list))


def transcripts():
    """The session's own, then those of the agents it started."""
    home = pathlib.Path(os.environ.get("CLAUDE_CONFIG_DIR") or pathlib.Path.home() / ".claude")
    session = os.environ.get("CLAUDE_CODE_SESSION_ID", "")
    if not re.fullmatch(r"[\w-]+", session):
        return []
    own = sorted(home.glob(f"projects/*/{session}.jsonl"))
    return own + [agent for file in own for agent in sorted(file.with_suffix("").rglob("*.jsonl"))]


def lines(files):
    """Every line as a `dict`, or `None` for one that is damaged."""
    for file in files:
        try:
            with file.open(encoding="utf-8", errors="replace") as opened:
                for line in opened:
                    try:
                        said = json.loads(line)
                    except (ValueError, RecursionError):
                        said = None
                    yield said if isinstance(said, dict) else None
        except OSError:
            yield None


def moment(line):
    try:
        at = datetime.fromisoformat(typed(line.get("timestamp"), str).replace("Z", "+00:00"))
        return at.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    except (ValueError, OverflowError):
        return None


def role(first):
    said = re.match(r"You are the (" + "|".join(ROLES) + r")\b(?!')", first, re.I)
    return next(role for role in ROLES if role.lower() == said[1].lower()) if said else UNKNOWN


def started_by(first):
    """The issue or the pull request in the GitHub trigger, which stands at the end of the first message."""
    trigger = first.rpartition("<github-trigger-context>")[2] if "<github-trigger-context>" in first else ""
    named = re.search(rf"https://github\.com/({NAME})/(?:issues|pull)/(\d+)", trigger)
    return [f"{named[1]}#{named[2]}"] if named else []


def claimed(command, printed):
    asked = re.search(rf"claim\.py[\"']?\s+[\"']?({NAME})[\"']?\s", command)
    mine = re.findall(r"^mine (\d+)$", printed, re.M) if "claim.py" in command else []
    return [f"{asked[1] if asked else ''}#{n}" for n in mine]


def opened(command, printed):
    """The pull request a command opened, however its answer was printed. Not told from another, it is left out."""
    for call in command.split("gh api")[1:]:
        path = re.search(r"""\brepos/([^\s"']+)/pulls(?=["'\s]|$)""", call)
        sends = re.search(r"\s(-X\s*POST|--method[\s=]POST|-f|-F|--field|--raw-field|--input)\b", call)
        if not path or not sends or re.search(r"\s(-X|--method)[\s=]*GET\b", call):
            continue
        url = rf"https://github\.com/({NAME})/pull/(\d+)"
        asked = path[1] if re.fullmatch(NAME, path[1]) else ""
        for found in (
            re.findall(rf'"html_url":\s*"{url}"', printed),
            re.findall(url, printed),
            [(asked, n) for n in re.findall(r"^(\d+)$", printed, re.M)],
        ):
            if found:
                return [f"{repo}#{n}" for repo, n in set(found)] if len(set(found)) == 1 else []
    return []


def once(items):
    """Each item once, whatever the case of its repository. One without a repository gives way to one of its number."""
    kept = {}
    for item in items:
        kept.setdefault(item.lower(), item)
    whole = {item.partition("#")[2] for item in kept if not item.startswith("#")}
    return [item for key, item in kept.items() if not key.startswith("#") or key[1:] not in whole]


def tokens(messages):
    """The counts of each model. A count that one of its messages lacks is not known for all of it."""
    models = {}
    for model, usage in messages:
        name = model if re.fullmatch(r"[\w.:@/\[\]-]{1,100}", model) else UNKNOWN
        sums = models.setdefault(name, dict.fromkeys(COUNTS, 0))
        for count, field in COUNTS.items():
            value = usage.get(field)
            known = type(value) is int and value >= 0 and sums[count] != UNKNOWN
            sums[count] = sums[count] + value if known else UNKNOWN
    return models


def measure(files):
    first, moments, messages, commands, items, damaged = None, [], {}, {}, [], 0
    for number, line in enumerate(lines(files)):
        if line is None:
            damaged += 1
            continue
        moments.append(moment(line))
        message = typed(line.get("message"), dict)
        content = message.get("content")
        if line.get("type") == "user" and first is None and text(content):
            first = text(content)
            items += started_by(first)
        # Claude Code writes its own errors as answers of a model named <synthetic>.
        if line.get("type") == "assistant" and "usage" in message and message.get("model") != "<synthetic>":
            # An answer has a line for each of its parts, all with the same id. The last one has the final counts.
            key = message.get("id") if isinstance(message.get("id"), str) else number
            messages[key] = typed(message.get("model"), str), typed(message["usage"], dict)
        for block in map(lambda block: typed(block, dict), typed(content, list)):
            if block.get("type") == "tool_use":
                command = typed(typed(block.get("input"), dict).get("command"), str)
                commands[str(block.get("id"))] = command
            if block.get("type") == "tool_result":
                command, printed = commands.get(str(block.get("tool_use_id")), ""), text(block.get("content"))
                items += claimed(command, printed) + opened(command, printed)
    moments = [at for at in moments if at]
    return {
        "session": session(),
        "role": role(first or ""),
        "worked_on": once(items) or UNKNOWN,
        "start": min(moments, default=UNKNOWN),
        "end": max(moments, default=UNKNOWN),
        "turns": len(messages) or UNKNOWN,
        "models": tokens(messages.values()) or UNKNOWN,
        "damaged_lines": damaged,
    }


def session():
    """The cloud session's id, which stays when it is woken on another machine."""
    given = os.environ.get("CLAUDE_CODE_REMOTE_SESSION_ID") or os.environ.get("CLAUDE_CODE_SESSION_ID", "")
    return given if re.fullmatch(r"[\w-]+", given) else UNKNOWN


def github(path, until, body=None):
    """The status and the body GitHub answers with: 0 when it did not answer in time."""
    asked = ["gh", "api", "-i", "-X", "PUT" if body else "GET", path, *(["--input", "-"] if body else [])]
    left = until - time.monotonic()
    if left <= 0:
        return 0, {}
    try:
        sent = json.dumps(body) if body else ""
        ran = subprocess.run(asked, input=sent, capture_output=True, text=True, timeout=left, check=False)
        head, _, said = ran.stdout.replace("\r\n", "\n").partition("\n\n")
        status = re.match(r"HTTP/\S+ (\d{3})\b", head)
        return int(status[1]) if status else 0, typed(json.loads(said), dict)
    except (OSError, subprocess.TimeoutExpired, ValueError):
        return 0, {}


def holds_more(old, record):
    """Whether the file GitHub has is of more than this transcript: a session woken elsewhere may have lost a part."""
    try:
        kept = typed(json.loads(base64.b64decode(typed(old.get("content"), str))), dict)
    except (ValueError, RecursionError):
        return False
    start, turns = typed(kept.get("start"), str), typed(kept.get("turns"), int)
    # A time begins with a digit, so "not known" sorts after every one.
    return start[:1].isdigit() and start < record["start"] or turns > record["turns"]


def write(repo, record, printed, until):
    """What went wrong, or nothing. The file is read each time: another write may have come first."""
    status, about = github(f"repos/{repo}", until)
    if status != 200:
        return f"GitHub did not say whether the repository is private (status {status})"
    if about.get("visibility") != "private":
        raise NotKept("the repository in FACTORY_USAGE_REPO is not private")
    name = record["session"]
    file = f"repos/{repo}/contents/usage/{name}.json"
    status, old = github(file, until)
    if status not in (200, 404):
        return f"GitHub did not say what is there now (status {status})"
    if status == 200 and holds_more(old, record):
        raise NotKept("the one that is there holds more than this transcript")
    body = {"message": f"Usage of {name}", "content": base64.b64encode(printed.encode()).decode()}
    status, _ = github(file, until, body | ({"sha": old.get("sha")} if status == 200 else {}))
    return None if status in (200, 201) else f"GitHub did not take it (status {status})"


def keep(record, printed):
    repo = os.environ.get("FACTORY_USAGE_REPO", "").strip()
    if not repo:
        return
    if record["turns"] == UNKNOWN:
        raise NotKept("no turn was found, and a record of an earlier end may be there")
    if not re.fullmatch(NAME, repo):
        raise NotKept("FACTORY_USAGE_REPO is not owner/name")
    if record["session"] == UNKNOWN:
        raise NotKept("the session has no id")
    until = time.monotonic() + LIMIT
    for pause in (1, 2, 4, 8, None):
        why = write(repo, record, printed, until)
        if why is None:
            return
        if pause is None or time.monotonic() + pause >= until:
            raise NotKept(why)
        time.sleep(pause)


def main(args):
    argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter).parse_args(args)
    if os.environ.get("CLAUDE_CODE_REMOTE") != "true" or not os.environ.get("FACTORY_ACCOUNT", "").strip():
        return 0
    try:
        files = transcripts()
        if not files:
            print("usage.py: there is no transcript of this session", file=sys.stderr)
        record = measure(files)
        if record["damaged_lines"]:
            print(f"usage.py: {record['damaged_lines']} lines of the transcripts could not be read", file=sys.stderr)
        printed = json.dumps(record) + "\n"
        sys.stdout.write(printed)
        sys.stdout.flush()
        keep(record, printed)
    except NotKept as why:
        print(f"usage.py: the record was not kept: {why}", file=sys.stderr)
    except Exception as fault:  # The run it measures must end well whatever is wrong here.
        # Only its kind: its words may hold a piece of the transcript.
        print(f"usage.py: the record was not kept: a fault of its own ({type(fault).__name__})", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
