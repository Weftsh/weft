#!/usr/bin/env python3
"""Lists the rules of a TLA+ model that no claim would miss: `tools/check-specs.sh --drop <Name>MC`, which gives this
the pinned TLC. Each rule of `<Name>.tla` is taken away once, and every config that must hold and reaches that module is
asked whether it notices. It is a list to read and no verdict: a rule may go unnoticed for a good reason.

A rule is a guard of an action (a conjunct with nothing primed in it, made TRUE) or the condition of an IF in an action
(made TRUE, then FALSE). An action is a definition that says something of the next state and that `Next` reaches, so
`Init`, the claims and the fairness are none. TLC's own parser says where they all are: a TLA+ list is read by its
columns, which nothing written here for the purpose would get right for long.

    TLC_LIMIT=60   how many seconds one run may take
    TLC_JOBS=4     how many run at once (else one a processor)
"""

import collections
import concurrent.futures
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import xml.etree.ElementTree as ElementTree

CHECK_SPECS = pathlib.Path(__file__).resolve().parent.parent / "check-specs.sh"
AND = ("$ConjList", "\\land")
# What holds other actions, and from which of its operands on: the first of an IF, of a CASE's arm and of `=>` is what it
# asks. A primed value is none of these: what is joined in one is no guard.
HOLDS_ACTIONS = {
    "$ConjList": 0, "\\land": 0, "$DisjList": 0, "\\lor": 0, "$IfThenElse": 1, "$Case": 0, "$Pair": 1, "=>": 1,
    "$BoundedExists": 0, "$UnboundedExists": 0, "$BoundedForall": 0, "$UnboundedForall": 0,
}
# TLC's exit codes (`EC.ExitStatus`): a claim broke, an assertion or a deadlock among them; or it stopped with an error, as
# it could not work a step or a claim out (255: a number too large). Out of memory says nothing of the model.
NOTICED = {10, 11, 12, 13, 14, 75, 76, 77, 255}
NO_MEMORY = re.compile(r"out ?of ?memory", re.I)
DOES_NOT_PARSE = {150, 151}

Rule = collections.namedtuple("Rule", "begin end action kind value text")


class Refused(Exception):
    """It could not run, and says why."""


class Tree:
    """A module and all it reaches, as TLC's parser read them."""

    def __init__(self, xml):
        self.entries = {entry.findtext("UID"): entry[1] for entry in ElementTree.fromstring(xml).iter("entry")}
        self.inner = {ref.text for let in self.entries_of("LetInNode") for ref in let.iterfind("opDefs/*/UID")}

    def entries_of(self, tag):
        return (node for entry in self.entries.values() for node in entry.iter(tag))

    def operator(self, node):
        """The name of the built-in operator `node` applies, or None."""
        ref = node.find("operator/BuiltInKindRef/UID")
        return None if ref is None else self.entries[ref.text].findtext("uniquename")

    def let(self, node):
        """The definitions of a LET."""
        return [self.entries[ref.text] for ref in node.iterfind("opDefs/*/UID")]

    def definition(self, name):
        for uid, entry in self.entries.items():
            if entry.tag == "UserDefinedOpKind" and entry.findtext("uniquename") == name and uid not in self.inner:
                return uid
        raise Refused(f"no definition {name}, which a config names")

    def steps(self, node):
        """The `Next` of each `[][Next]_vars` in a specification. Its fairness is never looked into."""
        operator = self.operator(node)
        if operator in AND:
            return [step for operand in node.find("operands") for step in self.steps(operand)]
        if operator == "[]":
            return [square.find("operands")[0] for square in node.find("operands") if self.operator(square) == "$SquareAct"]
        ref = node.find("operator/UserDefinedOpKindRef/UID")
        return [] if ref is None else self.steps(body(self.entries[ref.text]))

    def reached(self, node, seen):
        """Adds to `seen` every definition `node` calls, directly or not."""
        for ref in node.iterfind(".//UserDefinedOpKindRef/UID"):
            if ref.text not in seen and ref.text in self.entries:
                seen.add(ref.text)
                self.reached(self.entries[ref.text], seen)

    def guards(self, node):
        if level(node) < 2:
            return
        if node.tag == "LetInNode":
            for part in [node, *self.let(node)]:
                yield from self.guards(body(part))
        operator = self.operator(node)
        if operator not in HOLDS_ACTIONS:
            return
        for operand in node.find("operands")[HOLDS_ACTIONS[operator]:]:
            if operator in AND and level(operand) < 2:
                yield from self.conjuncts(operand)
            else:
                yield from self.guards(operand)

    def conjuncts(self, node):
        if self.operator(node) in AND:
            for operand in node.find("operands"):
                yield from self.conjuncts(operand)
        else:
            yield node

    def conditions(self, node):
        for inner in node.iter():
            if inner.tag == "LetInNode":
                for definition in self.let(inner):
                    yield from self.conditions(definition)
            elif inner.tag == "OpApplNode" and self.operator(inner) == "$IfThenElse":
                yield inner.find("operands")[0]


def body(node):
    return node.find("body")[0]


def level(node):
    """0 a constant, 1 of this state, 2 of the next one too, 3 of a whole run."""
    return int(node.findtext("level", "0"))


def place(node):
    """Where `node` begins, and the place after its end: line and column, from 0."""
    line, column = node.find("location/line"), node.find("location/column")
    begin = int(line.findtext("begin")) - 1, int(column.findtext("begin")) - 1
    return begin, (int(line.findtext("end")) - 1, int(column.findtext("end")))


def rules(module, source, tree, start):
    """The rules of `module` that a run from `start` reaches: what a config calls its SPECIFICATION, or its NEXT."""
    keyword, name = start
    first = tree.definition(name)
    seen = {first} if keyword == "NEXT" else set()
    for step in [tree.entries[first]] if keyword == "NEXT" else tree.steps(body(tree.entries[first])):
        tree.reached(step, seen)
    for uid in seen - tree.inner:
        action = tree.entries[uid]
        if action.tag != "UserDefinedOpKind" or level(action) != 2 or action.findtext("location/filename") != module:
            continue
        found = [("guard", "TRUE", node) for node in tree.guards(body(action))]
        found += [("IF", value, node) for node in tree.conditions(action) for value in ("TRUE", "FALSE")]
        for kind, value, node in found:
            begin, end = place(node)
            text = " ".join(re.sub(r"\\\*.*", "", cut(source, begin, end)).split())
            if text != value:
                yield Rule(begin, end, action.findtext("uniquename"), kind, value, text)


def cut(source, begin, end):
    lines = source.split("\n")[begin[0]:end[0] + 1]
    lines[-1] = lines[-1][:end[1]]
    lines[0] = lines[0][begin[1]:]
    return "\n".join(lines)


def without(source, rule):
    """`source` with the rule's value in its place. What follows it on its line stays in its column, on a line of its own
    where the value is longer than the rule was: a list that begins there is read by that column."""
    lines = source.split("\n")
    (first, left), (last, right) = rule.begin, rule.end
    changed, rest = lines[first][:left] + rule.value, lines[last][right:]
    if rest.strip() and (last > first or len(changed) > right):
        changed += "\n"
        rest = " " * right + rest
    elif rest.strip():
        rest = " " * (right - len(changed)) + rest
    return "\n".join([*lines[:first], *(changed + rest).split("\n"), *lines[last + 1:]])


def reaches(sources, module):
    """`module` and every module of `sources` it extends or instantiates, directly or not."""
    seen, left = set(), [module]
    while left:
        module = left.pop()
        if module in sources and module not in seen:
            seen.add(module)
            for extended, instance in re.findall(r"\bEXTENDS\s+(\w+(?:\s*,\s*\w+)*)|\bINSTANCE\s+(\w+)", sources[module]):
                left += re.findall(r"\w+", extended or instance)
    return seen


class Runs:
    """TLC's runs, each in a process group of its own, so that one that takes too long ends whole."""

    def __init__(self, limit):
        self.limit, self.going, self.stopped, self.lock = limit, set(), False, threading.Lock()

    def tlc(self, folder, config):
        """The exit code of TLC on `config` in `folder` and what it wrote, or None and why it gave no answer."""
        with self.lock:
            if self.stopped:
                raise Refused("stopped")
            run = subprocess.Popen(
                ["bash", CHECK_SPECS, "--one", config, config],
                env={**os.environ, "WEFT_TLC_WORK": str(folder)}, start_new_session=True,
            )
            self.going.add(run)
        try:
            run.wait(self.limit)
        except subprocess.TimeoutExpired:
            return None, f"{config} took longer than {self.limit:g} s"
        finally:
            self.end(run)
        code = folder / f"{config}.code"
        if not code.exists():
            raise Refused(f"the run of {config} was ended from outside")
        # `--one` ended it, twice, as it used no processor: that says nothing of the model.
        if (folder / f"{config}.still").exists():
            return None, f"TLC stood still 2 times on {config}"
        return int(code.read_text()), (folder / f"{config}.out").read_text(errors="replace")

    def end(self, run):
        with self.lock:
            self.going.discard(run)
            if run.poll() is None:
                os.killpg(run.pid, signal.SIGKILL)
        run.wait()

    def stop(self):
        with self.lock:
            self.stopped = True
            for run in self.going:
                if run.poll() is None:
                    os.killpg(run.pid, signal.SIGKILL)


def holds(code, out):
    return code == 0 and "No error has been found" in out


class Question:
    """A model, the configs that are asked, and a folder for the copies."""

    def __init__(self, specs, module, work, runs):
        self.specs, self.module, self.work, self.runs = specs, module, work, runs
        sources = {path.stem: path.read_text() for path in specs.glob("*.tla")}
        if module not in sources:
            raise Refused(f"no model {module}.tla in {specs}: name the module that has the rules, with MC after it")
        # TLC's parser counts a tab up to the next multiple of 8, and a rule is cut out by the columns it gives.
        self.source = sources[module].expandtabs(8)
        self.configs = [
            path.stem for path in sorted(specs.glob("*MC.cfg")) if module in reaches(sources, path.stem)
        ]
        if not self.configs:
            raise Refused(f"no config in {specs} reaches {module}.tla")
        self.modules = set().union(*(reaches(sources, config) for config in self.configs))

    def copy(self, name, source):
        folder = self.work / name
        folder.mkdir()
        for file in [f"{module}.tla" for module in self.modules] + [f"{config}.cfg" for config in self.configs]:
            shutil.copy(self.specs / file, folder)
        (folder / f"{self.module}.tla").write_text(source)
        return folder

    def rules(self, folder):
        found = set()
        for config in self.configs:
            # Its own temp folder: the parser copies its standard modules there, and two at once read one half written.
            read = subprocess.run(
                [os.environ["WEFT_TLC_JAVA"], f"-Djava.io.tmpdir={folder}", "-cp", os.environ["WEFT_TLC_JAR"],
                 "tla2sany.xml.XMLExporter", "-o", f"{config}.tla"],
                cwd=folder, capture_output=True, text=True,
            )
            if read.returncode != 0 or not read.stdout.startswith("<?xml"):
                raise Refused(f"{config}.tla does not parse:\n{read.stdout}{read.stderr}")
            start = re.search(r"^\s*(SPECIFICATION|NEXT)\s+(\w+)", (folder / f"{config}.cfg").read_text(), re.M)
            if start is None:
                raise Refused(f"{config}.cfg names no SPECIFICATION and no NEXT")
            found.update(rules(self.module, self.source, Tree(read.stdout), start.groups()))
        if not found:
            raise Refused(f"{self.module}.tla has no rule to take away: no guard and no IF in what its configs run")
        return sorted(found)

    def unchanged(self, folder, config):
        """How long `config` takes on the model as it is, which must hold: else every loss would look noticed."""
        began = time.monotonic()
        code, out = self.runs.tlc(folder, config)
        if code is None:
            raise Refused(f"{out} as it is: run it again, or give a run more time with TLC_LIMIT")
        if not holds(code, out):
            raise Refused(f"{config} does not hold as it is, so no loss could be told from that:\n{out[-3000:]}")
        return time.monotonic() - began

    def ask(self, number, rule):
        """`noticed`, `unnoticed`, or why it is not known."""
        folder = self.copy(f"rule-{number}", without(self.source, rule))
        unknown = []
        for config in self.configs:
            code, out = self.runs.tlc(folder, config)
            if code is None:
                unknown.append(out)
            elif code in NOTICED and not NO_MEMORY.search(out):
                break
            elif code in DOES_NOT_PARSE:
                raise Refused(f"a mistake of this tool: without {rule.text!r} the model does not parse:\n{out[-3000:]}")
            elif not holds(code, out):
                unknown.append(f"TLC stopped with {code} on {config}")
        else:
            shutil.rmtree(folder)
            return "; ".join(unknown) or "unnoticed"
        shutil.rmtree(folder)
        return "noticed"


def answer(specs, module, work, runs, pool):
    question = Question(specs, module, work, runs)
    folder = question.copy("unchanged", question.source)
    found = question.rules(folder)
    took = dict(zip(question.configs, pool.map(lambda config: question.unchanged(folder, config), question.configs)))
    question.configs.sort(key=took.get)
    print(f"{module}.tla: {len(found)} rules, asked of {', '.join(question.configs)}", flush=True)
    answers = list(pool.map(question.ask, range(len(found)), found))

    file = os.path.relpath(specs / f"{module}.tla")
    file = file if not file.startswith("..") else specs / f"{module}.tla"
    noticed, unnoticed = answers.count("noticed"), answers.count("unnoticed")
    unknown = len(found) - noticed - unnoticed
    for said, title, count in (("unnoticed", "No claim notices", unnoticed), (None, "Not known", unknown)):
        if count:
            print(f"\n{title}:")
        for rule, got in zip(found, answers):
            if got == said or (said is None and got not in ("noticed", "unnoticed")):
                why = "" if said else f" ({got})"
                print(f"{file}:{rule.begin[0] + 1}: {rule.action}: {rule.kind} made {rule.value}: {rule.text}{why}")
    print(f"\n{len(found)} tried: {noticed} noticed, {unnoticed} unnoticed, {unknown} not known")


def main(specs, model):
    for ends in (signal.SIGINT, signal.SIGTERM):
        signal.signal(ends, lambda number, _: sys.exit(128 + number))
    runs = Runs(float(os.environ.get("TLC_LIMIT", "60")))
    jobs = int(os.environ.get("TLC_JOBS") or os.cpu_count() or 2)
    with tempfile.TemporaryDirectory() as work, concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        try:
            answer(pathlib.Path(specs), model.removesuffix("MC"), pathlib.Path(work), runs, pool)
        except Refused as why:
            print(why, file=sys.stderr)
            return 1
        finally:
            runs.stop()
            pool.shutdown(cancel_futures=True)
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
