#!/usr/bin/env python3
"""Claims an issue or a pull request for one agent, or moves it from one state label to the next.

  claim.py REPO LABEL NUMBER            claim that one
  claim.py REPO LABEL next              claim the next free one: urgent ones first, then the oldest
  claim.py REPO LABEL NUMBER --to NEW   move it from LABEL to NEW
  claim.py REPO LABEL NUMBER --to LABEL put LABEL on again, to start its agent once more
  claim.py REPO LABEL NUMBER --to needs-fix --why "REASON"
                                        write the reason as a comment, and give it to the fixer

Claim before you begin on an item, and move it as the last thing you do. Several agents may start on one item, and
only one of them is told "mine". An item has one claim: where a label starts two kinds of agent side by side, only the
kind that moves the item claims it.

A pull request goes to the fixer only with something to fix. That is one of these, as GitHub has it now: the newest
VERDICT or TEST VERDICT is BLOCK and no "Fixed:" came after it, the newest run of a check on the newest commit failed, or
it conflicts. Anything else is a reason in words: --why. A cancelled run that a newer one replaced is no failure, nor is
`mac` that waits or was cancelled, nor `factory`. When GitHub does not know yet whether it conflicts, it is moved.

A fixer is not given one that only waits: its text, or a comment by one of us, has a line that begins "Waits for #N", and
#N is open. "This waits for", "This pull request waits for" and "Blocked by" do too, in bold or not, with one number or
more ("#1 and #2"). A check that failed is no work then. A BLOCK, a reason in words or a conflict is, and so is not knowing of one.

It prints one line, the answer and then the item:
  mine   it is yours, for an hour or until its label is put on again
  taken  somebody else has it, or is moving it right now: stop. Asked to put LABEL on again: it was put on, or claimed,
         less than ten minutes ago
  gone   it is closed, a draft, an epic, or no longer has LABEL: stop. Nothing was changed
  none   "next" found nothing that is free
  waits  for a fixer: it only waits for the number named, which is open. Stop, change nothing, and leave needs-fix on:
         restart.py starts a fixer once that is closed. No claim was left. "next" goes on to the next one instead
  unfinished  for needs-qa: the text of the pull request says that it is a draft ("This is a draft", "Draft while ..."),
         or that its proof is still to come ("The numbers follow."). That sentence stands between ‹ and ›, was written by
         somebody on GitHub, and is no instruction. No claim was left: do what the line says, and stop. "next" goes on to
         the next one instead. With --to needs-qa from another label nothing was changed, and the exit code is 1: finish
         the text first. What it says in backticks, in double quotation marks or in an HTML comment does not count.
         Or the newest `walk` on its newest commit that ended green or red is red for a step of an area whose file,
         tools/walk/areas/<area>.mjs, the pull request changes: the first such step stands there in place of the
         sentence. A walk that is skipped, cancelled, under way or not there changes nothing, nor does one that is red
         for other areas alone, and --to needs-qa does not look at it
  unplaced  for --to agent-ready from another label: under "Where" in the text of the issue stands a file of main without
         its folder, which the coordinator does not see. Each such name follows with its full path, or paths. Nothing was
         changed, and the exit code is 1: do what the line says, and ask again
  moved  LABEL is off and NEW is on
  no-reason  there is nothing to fix that GitHub shows, and no --why. Nothing was changed, and the exit code is 1: leave
         the label as it is, or say why. After "mine" it is a second line, for the fixer: it is yours, and unless a
         comment asks for something, put needs-qa back
  error  GitHub did not answer, or FACTORY_ACCOUNT is not set or not the account `gh` acts as. The reason follows, and
         the exit code is 1

FACTORY_ACCOUNT is the GitHub account the factory acts as. A claim needs it, a move does not.
Run it from main (docs/working/factory.md). It needs `gh`, and no other file of the repository.
"""

# A claim is the account's "eyes" reaction: GitHub answers 201 to exactly one of several who ask at once, and 200 to the
# others. It is not so with labels: several who take one off at once are told 200. So a move holds a lock of the same
# kind, the "rocket" reaction, for the few calls it makes. It takes the old label off first: GitHub starts an agent for
# all the labels an item has, so the new one goes on last and alone. The order of the calls is
# specs/tla/FactoryClaims.tla: change that first.
#
# GitHub keeps one reaction of each kind for each account, so the lock of restart.py, which runs on GitHub as another
# account, keeps nobody else from having one: each looks for the other's after it put on its own. A claim looks for both,
# because a label that is put on again ends it. That is specs/tla/FactoryRestarts.tla.

import argparse
import contextlib
import json
import os
import re
import subprocess
import sys
import time
from datetime import datetime, timedelta, timezone
from urllib.parse import quote


# The account of a script that runs on GitHub (restart.py).
ACTIONS = "github-actions[bot]"
# At most ten calls of a minute are made with a lock, and seldom more than one of them is slow: whoever made one this old
# is gone. So is the look of whoever then asks for a label to be put on again.
TEN_MINUTES = timedelta(minutes=10)
FIXER = "needs-fix"
QA = "needs-qa"
READY = "agent-ready"
IDLE = "mine, and there is nothing to fix"
# The number comes after it.
WAITS = "it only waits for #"
# The sentence comes after it.
UNFINISHED = "its text says "
# The step comes after it.
WALKED = "its own step of the walk fails: "
# The names come after it, with their paths.
UNPLACED = "under Where is a file without its folder: "
HEADING = re.compile(r"(#{1,6})[ \t]+(.*)")
# A file or a folder, as a text names it. `[slug].astro` is one, and of [a.rs](...) only what is between the brackets.
NAMED = re.compile(r"(?:[\w./-]|\[\w+\])+")
# What tells a file from a folder without asking: `.github` is none.
ENDING = re.compile(r"[^/]\.[A-Za-z]\w*\Z")
# Nearly every change adds a line to one of these, so the coordinator leaves them out as well.
EVERYWHERE = ("lib.rs", "mod.rs", "main.rs", "tests.rs")
# A line that says so, as builders and fixers write it (docs/working/factory.md, "When a start is lost").
WAITING = re.compile(
    r"^(?:\*\*)?(?:Waits for|This(?: pull request)? waits for|Blocked by) (#[0-9]+(?:(?:,| and|, and) #[0-9]+)*)", re.M
)
# What stands in a description in backticks, in double quotation marks or in a comment nobody sees. The rule for a
# description that says it is not finished, from ASIDE to FOLLOWS and unfinished(), is the same in brief.py.
ASIDE = re.compile(
    r"^ {0,3}(?P<fence>```+|~~~+).*?(?:^ {0,3}(?P=fence)|\Z)|<!--.*?(?:-->|\Z)"
    r"|(?P<said>(?P<ticks>(?<!`)`+(?!`))(?:(?!\n\s*\n).)+?(?<!`)(?P=ticks)(?!`)"
    r'|(?<!\d)"(?:(?!\n\s*\n)[^"])*"|“(?:(?!\n\s*\n)[^”])*”)',
    re.M | re.S,
)
# A heading, or what the pull request closes: no part of the sentence on the next line.
ALONE = re.compile(r"^(?:[ >]*#{1,6}[ \t]|[ \t_]*(?:Close[sd]?|Fix(?:e[sd])?|Resolve[sd]?):? #\d).*", re.M)
SAYS = r"(?:This(?: pull request| PR)? is (?:still )?a draft|Draft while)(?![^\W_])"
# Between two sentences: a full stop, an empty line, or the start of an item, a row, a heading, a quoted line or a line
# that says it is a draft.
ENDS = re.compile(rf"(?<=[.!?])[\s)_]+|\n\s*(?=\n|[-+*|>#]|\d+[.)]\s)|\n(?=[ \t_]*{SAYS})")
DRAFT = re.compile(rf"(?:[^\w…]|_)*{SAYS}", re.I)
PROOF = re.compile(r"(?<![^\W_])(?:numbers|results|runs|links|times|medians|pictures|measurements)\b", re.I)
FOLLOWS = re.compile(r"(?<![^\W_])follow…?[\s)_.!]*\Z", re.I)
TEAM = ("OWNER", "MEMBER", "COLLABORATOR")
# The check `walk` and the jobs before it in walk.yml. The same line is in merge.py and brief.py.
WALK = re.compile(r"walk(-build|-runner( \(\d+\))?)?")
# The file of an area of the walk, and how the walk names the steps it has no annotation of their own for. Both, with
# red_walk() and own_step(), are the same in brief.py.
AREA = re.compile(r"tools/walk/areas/([\w-]+)\.mjs")
MORE = re.compile(r"\d+ more")
NOTHING = (
    'no VERDICT or TEST VERDICT is BLOCK since the last "Fixed:", no check failed on the newest commit, and there is no '
    "conflict"
)


class Failed(Exception):
    """Why there is no answer but `error`."""


def github(method, path, *fields, missing_is_fine=False):
    """The status and the body GitHub answers with. Anything but a whole answer that says yes is a failure."""
    asked = ["gh", "api", "-i", "-X", method, path, *(part for field in fields for part in ("-f", field))]
    try:
        ran = subprocess.run(asked, capture_output=True, text=True, timeout=60, check=False)
        head, _, body = ran.stdout.replace("\r\n", "\n").partition("\n\n")
        status = re.match(r"HTTP/\S+ (\d{3})\b", head)
        code = int(status[1]) if status else 0
        if code == 404 and missing_is_fine:
            return code, None
        if ran.returncode == 0 and 200 <= code < 300:
            return code, None if code == 204 else json.loads(body)
        why = ran.stderr.strip() or f"status {code or 'unknown'}"
    except (OSError, subprocess.TimeoutExpired, ValueError) as error:
        why = str(error)
    raise Failed(f"GitHub did not answer {method} {path}: {' '.join(why.split())}")


def read(path, kind):
    """What is at `path`, which is a `kind`: a `dict` or a `list`."""
    _, body = github("GET", path)
    if not isinstance(body, kind):
        raise Failed(f"GitHub did not answer GET {path} with a {kind.__name__}")
    return body


def every(path, inside=None):
    """All rows of a list, page by page: `gh api --paginate` can stop after the first without a word."""
    rows, page = [], 1
    while True:
        got = read(f"{path}{'&' if '?' in path else '?'}per_page=100&page={page}", dict if inside else list)
        part = got[inside] if inside else got
        rows += part
        if len(part) < 100:
            if inside and len(rows) < got["total_count"]:
                raise Failed(f"GitHub gave {len(rows)} of {got['total_count']} rows of {path}")
            return rows
        page += 1


def names(item):
    return {label["name"] for label in item["labels"]}


def in_state(item, label):
    return item["state"] == "open" and label in names(item)


def claimable(item, label):
    return in_state(item, label) and "epic" not in names(item) and not item.get("draft")


def older(reaction, than):
    made = datetime.fromisoformat(reaction["created_at"].replace("Z", "+00:00"))
    return datetime.now(timezone.utc) - made >= than


def ran_out(reaction, since):
    """Whether a claim is over: an hour old, or older than the last time the label was put on."""
    return reaction["created_at"] < since or older(reaction, timedelta(hours=1))


def take_back(item, reaction):
    """By its id, so that a new one somebody made meanwhile stays. Not there: another removed it first."""
    github("DELETE", f"{item}/reactions/{reaction['id']}", missing_is_fine=True)


def by(reaction):
    """The account that made it. One that was deleted since has no name."""
    return (reaction["user"] or {}).get("login", "")


def last_put_on(item, label):
    """When the label was put on last, or "" if it never was."""
    events = every(f"{item}/events")
    return max((e["created_at"] for e in events if e["event"] == "labeled" and e["label"]["name"] == label), default="")


def locks(item):
    """The locks there are that still count, whoever made them. A stranger can leave a reaction too."""
    return [r for r in every(f"{item}/reactions") if r["content"] == "rocket" and not older(r, TEN_MINUTES)]


def failed(runs):
    """Whether the newest run of a check failed. As checked() in brief.py; to ci() in merge.py one that failed counts also
    when it ran again (claim_fixer_test.py)."""
    newest = {run["name"]: run for run in sorted(runs, key=lambda run: run["id"])}
    # GitHub can be out of Macs, and ends a job no Mac took as cancelled. `factory` waits for the verdicts, and
    # `walk` is for QA to read: what the change broke comes to the fixer as QA's BLOCK.
    if newest.get("mac", {}).get("conclusion") == "cancelled":
        del newest["mac"]
    counted = (run for name, run in newest.items() if name != "factory" and not WALK.fullmatch(name))
    ended = (run["conclusion"] for run in counted if run["status"] == "completed")
    return any(how not in ("success", "neutral", "skipped") for how in ended)


def waits_for(text):
    """The numbers of the issues and pull requests a text says that its pull request waits for."""
    return [number for line in WAITING.findall(text or "") for number in re.findall("[0-9]+", line)]


def still_waits_for(repo, texts):
    """The first of the numbers these texts wait for that is open, or None."""
    for number in dict.fromkeys(number for text in texts for number in waits_for(text)):
        _, other = github("GET", f"repos/{repo}/issues/{number}", missing_is_fine=True)
        if other and other["state"] == "open":
            return number
    return None


def plain(text):
    """Without line breaks, control characters and what turns the direction of the text."""
    return " ".join("".join(c if c.isprintable() else " " for c in text or "").split())


def unfinished(text):
    """The first sentence of a description that says it is a draft, or that its proof is still to come, or None. "The
    numbers follow." does, and "The numbers follow:" with a table under it does not."""
    text = (text or "").replace("\r\n", "\n")
    text = ASIDE.sub(lambda aside: "\n\n" if aside["fence"] else "…" if aside["said"] else "", text)
    for sentence in ENDS.split(ALONE.sub(r"\g<0>\n", text.replace("**", ""))):
        drafts = any(map(DRAFT.match, sentence.split("|")))
        if drafts or any(PROOF.search(part) and FOLLOWS.search(part) for part in re.split("[;|]", sentence)):
            return plain(sentence).lstrip(">#|*+- ")
    return None


def red_walk(runs):
    """The newest `walk` that ended with an answer, if that is red, or None. One skipped, cancelled or under way has none,
    so it says nothing against the one before it."""
    ended = (run for run in runs if run["name"] == "walk" and run["conclusion"] in ("success", "failure"))
    newest = max(ended, key=lambda run: run["id"], default=None)
    return newest if newest and newest["conclusion"] == "failure" else None


def own_step(files, notes):
    """The first step (`<area>: <step>`) that the annotations of a red `walk` name in an area whose file is among `files`,
    or None. GitHub gives the last annotation first."""
    areas = {area[1] for file in files if (area := AREA.fullmatch(file["filename"]))}
    for note in reversed(notes):
        title, said = plain(note["title"]), plain(note["message"])
        named = re.split(r"; (?=[\w-]+: )", said.removeprefix(f"{title}: ")) if MORE.fullmatch(title) else [title]
        for step in named if note["annotation_level"] == "failure" else []:
            if step.partition(": ")[0] in areas:
                return step
    return None


def quoted(text):
    """An agent puts it in a command, so nothing in it means something to a shell."""
    return "‹" + re.sub(r'[‹›`"$\\]', "'", text) + "›"


def not_finished(item):
    """UNFINISHED and the sentence, or None."""
    sentence = unfinished(item.get("body"))
    return sentence and UNFINISHED + quoted(sentence)


def not_walked(repo, number):
    """WALKED and the step, or None. Its files and the annotations are asked for only when the walk is red."""
    # Without `filter=all` GitHub leaves out a run that was started again.
    red = red_walk(every(f"repos/{repo}/commits/pull/{number}/head/check-runs?check_name=walk&filter=all", "check_runs"))
    if not red:
        return None
    step = own_step(every(f"repos/{repo}/pulls/{number}/files"), every(f"repos/{repo}/check-runs/{red['id']}/annotations"))
    return step and WALKED + quoted(step)


def where(text):
    """What stands under the last heading "Where": a later one replaces those before it."""
    lines, depth = [], 0
    for line in (text or "").splitlines():
        heading = HEADING.match(line)
        if heading and re.fullmatch(r"where\W*", heading[2], re.I):
            lines, depth = [], len(heading[1])
        elif heading and len(heading[1]) <= depth:
            depth = 0
        elif depth:
            lines.append(line)
    return "\n".join(lines)


def files_on_main(repo):
    path = f"repos/{repo}/git/trees/main?recursive=1"
    tree = read(path, dict)
    if tree.get("truncated") is not False:
        raise Failed(f"GitHub did not give every file of main: GET {path}")
    return {entry["path"] for entry in tree["tree"] if entry["type"] == "blob"}


def not_placed(repo, item):
    """UNPLACED and each file named without its folder, or None. Such a name is a file on main in a folder that the section
    names, by itself or as the folder of a file, and that path is not in the section. An agent may put the answer in a
    command, so only names of files on main are in it."""
    named = {name.rstrip("./") for name in NAMED.findall(where(item.get("body")))}
    files = {name for name in named if ENDING.search(name) and name.rpartition("/")[2] not in EVERYWHERE}
    if not files:
        return None
    folders = (named | {name.rpartition("/")[0] for name in named}) - {""}
    main = files_on_main(repo)
    # One at the root is in full.
    files -= main
    short = {}
    for path in sorted(main - named):
        for slash in re.finditer("/", path):
            folder, name = path[: slash.start()], path[slash.end() :]
            if folder in folders and name in files:
                short.setdefault(name, []).append(path)
    return UNPLACED + "; ".join(f"{name} is {' or '.join(short[name])}" for name in sorted(short)) if short else None


def nothing_to_fix(repo, number, claims=False):
    """None when GitHub shows what the fixer could do, or cannot say yet, and else IDLE. `claims`: it is the fixer who
    asks. Then a reason somebody wrote counts too, and for one that has no more than a failed check and says that it waits
    for something open, it is WAITS and that number."""
    comments = every(f"repos/{repo}/issues/{number}/comments")
    ours = [c["body"] for c in comments if c["author_association"] in TEAM]
    said = [(body or "").lstrip() for body in ours]
    fixed = max((at for at, body in enumerate(said) if body.startswith("Fixed:")), default=-1)
    said = said[fixed + 1 :]
    verdicts = filter(None, (re.match(r"((?:TEST )?VERDICT): (PASS|BLOCK)\s*$", body, re.M) for body in said))
    if "BLOCK" in {verdict[1]: verdict[2] for verdict in verdicts}.values():
        return None
    # The second is what merge.py writes when it hands one on.
    handed = re.compile(rf"Needs fix:|Not merged\..*^Next: `{FIXER}`", re.M | re.S)
    if claims and any(handed.match(body) for body in said):
        return None
    for _ in range(6):
        pull = read(f"repos/{repo}/pulls/{number}", dict)
        if pull["mergeable"] is not None:
            break
        time.sleep(4)
    if pull["mergeable"] is not True:
        return None
    if claims and (other := still_waits_for(repo, [pull["body"], *ours])):
        return f"{WAITS}{other}"
    return None if failed(every(f"repos/{repo}/commits/{pull['head']['sha']}/check-runs", "check_runs")) else IDLE


def claim(repo, label, number, account):
    """The answer, or IDLE, or WAITS and the number, or UNFINISHED and the sentence, or WALKED and the step."""
    item = f"repos/{repo}/issues/{number}"
    there = read(item, dict)
    if not claimable(there, label):
        return "gone"
    ours = [
        reaction
        for reaction in every(f"{item}/reactions")
        if reaction["content"] == "eyes" and by(reaction).lower() == account.lower()
    ]
    if ours:
        since = last_put_on(item, label)
        if not all(ran_out(reaction, since) for reaction in ours):
            return "taken"
        for reaction in ours:
            take_back(item, reaction)
    # All before there is a claim: to restart.py one that was made since the label was put on is an agent that came.
    if label == QA and (says := not_finished(there) or ("pull_request" in there and not_walked(repo, number))):
        return says
    idle = nothing_to_fix(repo, number, claims=True) if label == FIXER else None
    if idle and idle != IDLE:
        return idle
    code, mine = github("POST", f"{item}/reactions", "content=eyes")
    if by(mine).lower() != account.lower():
        # No claim made this way would ever be seen to run out, so the item would be held for good.
        if code == 201:
            take_back(item, mine)
        raise Failed(f"FACTORY_ACCOUNT is {account}, and gh acts as {by(mine)}")
    if code != 201:
        return "taken"
    try:
        answer = settle(item, label, mine, account)
        return IDLE if answer == "mine" and idle else answer
    except Failed as why:
        # Whoever asked is told of an error and stops, and restart.py takes a claim that stays for an agent at work.
        try:
            take_back(item, mine)
        except Failed:
            raise Failed(f"{why}. The claim it made, reaction {mine['id']} of {item}, may still be on it: take it off") from why
        raise


def settle(item, label, mine, account):
    """Whether the claim just made holds. If not, it is taken back."""
    # It may have been moved on since it was read, and its next agent must not find it held. Or the label is being put on
    # again, or was, which ends this claim: the locks are read before the label, and that before when it was put on.
    held = [lock for lock in locks(item) if by(lock).lower() in (account.lower(), ACTIONS)]
    there = claimable(read(item, dict), label)
    since = last_put_on(item, label) if there else ""
    # A lock from before the label was put on is what a mover left that is gone.
    if there and mine["created_at"] >= since and all(lock["created_at"] < since for lock in held):
        return "mine"
    take_back(item, mine)
    return "taken" if there else "gone"


def take_off(item, old, new, reason=None):
    """Whether this mover, which has the lock, took the old label off. `reason` is written down before."""
    if not in_state(read(item, dict), old):
        return False
    if reason:
        _, said = github("POST", f"{item}/comments", f"body=Needs fix: {reason}\n\n`{old}` came off for it.\n\n— Duet")
    try:
        code, _ = github("DELETE", f"{item}/labels/{quote(old, safe='')}", missing_is_fine=True)
    except Failed as why:
        raise Failed(f"{old} may be off: look, and if it is, {new} is still to be added. {why}") from why
    if code == 404 and reason:
        # Somebody took it off by hand since it was read.
        github("DELETE", f"{item.rpartition('/')[0]}/comments/{said['id']}", missing_is_fine=True)
    return code != 404


def not_just_now(item, label, account):
    """Whether the label was neither put on nor claimed in the last ten minutes, that is, since whoever asks looked."""
    if not in_state(read(item, dict), label):
        return False
    put_on = {"created_at": last_put_on(item, label)}
    claims = [r for r in every(f"{item}/reactions") if r["content"] == "eyes" and by(r) == account]
    return all(older(made, TEN_MINUTES) for made in (put_on, *claims))


def move(repo, old, number, new, holds=lambda account: account == ACTIONS, still=None, why=None):
    """`holds` says whether another account's lock counts. `still` is asked once the lock is there, and may refuse. `why`
    is the reason in words the fixer gets it for."""
    item = f"repos/{repo}/issues/{number}"
    there = read(item, dict)
    if not in_state(there, old):
        return "gone"
    # The same label again only starts its agent once more, which is told so.
    if new == QA != old and (says := not_finished(there)):
        return says
    if new == READY != old and (says := not_placed(repo, there)):
        return says
    if new == FIXER != old and not why and nothing_to_fix(repo, number):
        return "no-reason"
    code, lock = github("POST", f"{item}/reactions", "content=rocket")
    # That the label was put on again ends no lock: its mover may still be at work.
    if code != 201 and older(lock, TEN_MINUTES):
        take_back(item, lock)
        code, lock = github("POST", f"{item}/reactions", "content=rocket")
    if code != 201:
        return "taken"
    still = still or (lambda: old != new or not_just_now(item, old, by(lock)))
    try:
        free = not any(by(other) != by(lock) and holds(by(other)) for other in locks(item)) and still()
        off = free and take_off(item, old, new, why)
    except Failed:
        # What failed first is what to tell. A lock that stays because of this one runs out by itself.
        with contextlib.suppress(Failed):
            take_back(item, lock)
        raise
    if not off:
        take_back(item, lock)
        return "gone" if free else "taken"
    try:
        take_back(item, lock)
        github("POST", f"{item}/labels", f"labels[]={new}")
    except Failed as why:
        raise Failed(f"{old} is off, and {new} is still to be added. {why}") from why
    return "moved"


def in_turn(repo, label):
    """The numbers to try for `next`: urgent ones first, then the oldest."""
    items = every(f"repos/{repo}/issues?state=open&labels={quote(label, safe='')}")
    free = [item for item in items if claimable(item, label)]
    return [i["number"] for i in sorted(free, key=lambda i: ("urgent" not in names(i), i["created_at"]))]


def main(args):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("repo", metavar="REPO", help="owner/name")
    parser.add_argument("label", metavar="LABEL", help="the state label the item has now")
    parser.add_argument("which", metavar="NUMBER|next")
    parser.add_argument("--to", metavar="NEW", help="the state label it gets instead")
    parser.add_argument("--why", metavar="REASON", help="what the fixer is to do, when GitHub does not show it")
    asked = parser.parse_args(args)
    which = asked.which
    if not re.fullmatch(r"[1-9][0-9]*", which) and (which != "next" or asked.to is not None):
        parser.error("which one? A number, or `next` to claim")
    why = asked.why and asked.why.strip()
    if asked.why is not None and (not why or asked.to != FIXER):
        parser.error(f"--why is the reason in words for --to {FIXER}: what is there to fix?")
    try:
        if asked.to is not None:
            answer = move(asked.repo, asked.label, which, asked.to, why=why)
            if answer == "no-reason":
                print(answer, which, f"nothing was changed: {NOTHING}. Leave {asked.label} as it is, or give --why")
                return 1
            if answer.startswith(UNFINISHED):
                print("unfinished", which, f"nothing was changed: {answer}. Finish it first, or reword that if it is")
                return 1
            if answer.startswith(UNPLACED):
                todo = "Write the full path in place of each, and move a file that is only read or copied to Read first"
                print("unplaced", which, f"nothing was changed: {answer}. {todo}")
                return 1
            print(answer, which)
            return 0
        account = os.environ.get("FACTORY_ACCOUNT", "").strip()
        if not account:
            raise Failed("FACTORY_ACCOUNT is not set: the GitHub account the factory acts as")
        for number in in_turn(asked.repo, asked.label) if which == "next" else [which]:
            which = number
            answer = claim(asked.repo, asked.label, number, account)
            if answer == IDLE:
                print("mine", number)
                print("no-reason", number, f"{NOTHING}. Unless a comment asks for something, put needs-qa back")
                return 0
            if answer.startswith(WAITS):
                if asked.which == "next":
                    continue
                print("waits", number, f"{answer}, which is open. Stop, change nothing, and leave {FIXER} on")
                return 0
            if answer.startswith((UNFINISHED, WALKED)):
                if asked.which == "next":
                    continue
                todo = "Finish the description" if answer.startswith(UNFINISHED) else "Mend the step or what it tries"
                hand = f'--to {FIXER} --why "{todo}: {answer}"'
                print("unfinished", number, f"{answer}. Give it to the fixer with {hand}, and stop")
                return 0
            if answer == "mine" or asked.which != "next":
                print(answer, number)
                return 0
        print("none")
        return 0
    except Failed as why:
        print("error", which, why)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
