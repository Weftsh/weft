# Refuses a wait in the `*_test.py` it is given that gives up in under a minute, or after a time it cannot read (issues 2380
# and 2381).
# xtask runs this with `python3 -B -c`; paths relative to the repository root follow as arguments.
from __future__ import annotations

import ast
import io
import itertools
import math
import re
import sys
import tokenize

AT_LEAST = 60
SHORT = (
    "gives up after {:.3g} seconds, and a crowded machine may take longer to start, answer or end (issue 2380): wait "
    "{} seconds or more, which costs nothing when it comes sooner. One that is meant to be short ends this line with "
    "`# short: <why>`"
)
UNREAD = (
    "how long this waits cannot be read here: say it in numbers, {} seconds or more in all. One that is meant to be "
    "short, or that passes on what its caller gave, ends this line with `# short: <why>`"
)
MEANT = re.compile(r"#\s*short:\s*\S")
SUMS = {ast.Add: lambda a, b: a + b, ast.Sub: lambda a, b: a - b, ast.Mult: lambda a, b: a * b}
LOOPS = (ast.For, ast.AsyncFor, ast.While)
# What is written in these does not run where it stands.
APART = (ast.FunctionDef, ast.AsyncFunctionDef, ast.Lambda, ast.ClassDef)


def main(paths: list[str]) -> int:
    problems = 0
    for path in paths:
        try:
            with open(path, encoding="utf-8") as file:
                found = of(file.read())
        except (OSError, SyntaxError, ValueError, MemoryError, tokenize.TokenError) as error:
            found = [(getattr(error, "lineno", None) or 1, f"its waits cannot be read: {error}")]
        for line, message in found:
            print(f"{path}:{line}: {message}")
            problems += 1
    return 1 if problems else 0


def of(source: str) -> list[tuple[int, str]]:
    tree = list(ast.walk(ast.parse(source)))  # From the outside in.
    # Most files have none, and reading one for its comments takes as long as all the rest.
    tokens = tokenize.generate_tokens(io.StringIO(source).readline) if "short:" in source else ()
    meant = {token.start[0] for token in tokens if token.type == tokenize.COMMENT and MEANT.match(token.string)}
    found = set()
    for first, last, limits in itertools.chain(deadlines(tree), waits(tree), timeouts(tree), counted(tree)):
        if meant.intersection(range(first, last + 1)):
            continue
        if limits is None:
            found.add((first, UNREAD.format(AT_LEAST)))
            continue
        # Nothing is waited for with a limit of 0, and a tenth has no exact value in binary.
        short = [limit for limit in limits if 0 < limit < AT_LEAST - 0.001]
        if short:
            found.add((first, SHORT.format(min(short), AT_LEAST)))
    return sorted(found)


# Each of these four yields the first and last line a wait may be excused on, and its limits: none where they cannot be read.


def deadlines(tree: list[ast.AST]):
    """`time.monotonic() + N`, and the same of a name or an attribute that holds what the clock said. A lambda that is only such a sum is a
    clock itself, set forward."""
    clocks = called(tree, "monotonic")
    said = {name for name, value in bound(tree) if is_call(value, clocks)}

    def is_clock(node: ast.AST) -> bool:
        return is_call(node, clocks) or name_of(node) in said

    within, moved = set(), {node.body for node in tree if isinstance(node, ast.Lambda)}
    for node in tree:  # A whole sum comes before the sums in it.
        if isinstance(node, ast.AugAssign) and isinstance(node.op, ast.Add) and is_clock(node.target):
            yield node.lineno, node.end_lineno, numbers(node.value)
        if not is_sum(node) or node in within:
            continue
        added, taken = terms(node, within)
        clocks_added = [part for part in added if is_clock(part)]
        # One clock less another is how long something took, and one with nothing added is no limit.
        if len(clocks_added) == 1 < len(added) and node not in moved and not any(map(is_clock, taken)):
            limits = [numbers(part) for part in added if part not in clocks_added]
            less = [each(lambda one: -one[0], [numbers(part)]) for part in taken]
            yield node.lineno, node.end_lineno, each(sum, limits + less)


def is_sum(node: ast.AST) -> bool:
    return isinstance(node, ast.BinOp) and isinstance(node.op, (ast.Add, ast.Sub))


def terms(node: ast.AST, within: set) -> tuple[list, list]:
    """What a sum adds and what it takes away. The sums in it join `within`."""
    if not is_sum(node):
        return [node], []
    within.add(node)
    (added, taken), (more, less) = terms(node.left, within), terms(node.right, within)
    return (added + more, taken + less) if isinstance(node.op, ast.Add) else (added + less, taken + more)


def waits(tree: list[ast.AST]):
    """`.wait(N)`, `.wait(timeout=N)` and `.settimeout(N)`. With no limit, or with None, it waits for ever."""
    for node in tree:
        if is_method(node, "wait", "settimeout"):
            limits = [word.value for word in node.keywords if word.arg in ("timeout", None)] + node.args
            if limits:
                yield node.func.end_lineno, node.end_lineno, numbers(limits[0])


def is_method(node: ast.AST, *names: str) -> bool:
    return isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute) and node.func.attr in names


def timeouts(tree: list[ast.AST]):
    """`timeout=N` in any other call, and as what a function takes when it is given none."""
    for node in tree:
        if isinstance(node, ast.Call) and not is_method(node, "wait"):
            limits = [(word, word.value) for word in node.keywords if word.arg == "timeout"]
        elif isinstance(node, ast.arguments):
            names = node.posonlyargs + node.args
            taken = [*zip(names[len(names) - len(node.defaults):], node.defaults), *zip(node.kwonlyargs, node.kw_defaults)]
            limits = [(name, value) for name, value in taken if name.arg == "timeout" and value]
        else:
            continue
        for name, value in limits:
            yield name.lineno, value.end_lineno, numbers(value)


def counted(tree: list[ast.AST]):
    """A loop over `range(...)` that sleeps, and that a `break` or a `return` leaves early."""
    sleeps = called(tree, "sleep")
    for node in tree:
        if not (isinstance(node, ast.For) and is_call(node.iter, {"range"})):
            continue
        naps = [part for part in inside(node.body, LOOPS) if is_call(part, sleeps)]
        breaks = any(isinstance(part, ast.Break) for part in inside(node.body, LOOPS))
        if naps and (breaks or any(isinstance(part, ast.Return) for part in inside(node.body, ()))):
            ends = [numbers(end) for end in node.iter.args]
            whole = all(end and all(isinstance(one, int) for one in end) for end in ends)
            times = each(lambda ends: len(range(*ends)), ends) if whole else None
            nap = each(sum, [numbers(nap.args[0]) if nap.args else None for nap in naps])
            # One that sleeps for no time at all gives up too.
            seconds = each(lambda both: both[0] and max(both[0] * both[1], 0.001), [times, nap])
            yield node.lineno, node.iter.end_lineno, seconds


def inside(body: list, but: tuple):
    """What runs in `body` itself: not in a function that it only makes, nor in what is one of `but`."""
    for node in body:
        yield node
        if not isinstance(node, APART + but):
            yield from inside(list(ast.iter_child_nodes(node)), but)


def bound(tree: list[ast.AST]):
    """Each name that is given a value, with the value. An attribute counts by its own name, whatever it is of."""
    for node in tree:
        if isinstance(node, (ast.AnnAssign, ast.NamedExpr)):
            pairs = [(node.target, node.value)]
        elif isinstance(node, ast.Assign):
            pairs = [(target, node.value) for target in node.targets]
        else:
            continue
        for target, value in pairs:
            both = isinstance(target, ast.Tuple) and isinstance(value, ast.Tuple)
            for name, one in zip(target.elts, value.elts) if both else [(target, value)]:
                if name_of(name):
                    yield name_of(name), one


def name_of(node: ast.AST) -> str | None:
    return getattr(node, "id", None) or getattr(node, "attr", None)


def called(tree: list[ast.AST], function: str) -> set[str]:
    """`function` and the names that stand for it in this file, in capitals too, as one test file has it from another."""
    names = {function, function.upper()}
    for node in tree:
        if isinstance(node, ast.ImportFrom):
            names.update(one.asname for one in node.names if one.name in names and one.asname)
    names.update(name for name, value in bound(tree) if isinstance(value, ast.Attribute) and value.attr == function)
    return names


def is_call(node: ast.AST | None, names: set[str]) -> bool:
    if not isinstance(node, ast.Call):
        return False
    return name_of(node.func) in names


def numbers(node: ast.AST) -> list[float] | None:
    """Every number that `node` can be, or None where it is not written in numbers."""
    if isinstance(node, ast.Constant):
        if node.value is None:
            return [math.inf]
        return [node.value] if type(node.value) in (int, float) else None
    if isinstance(node, ast.IfExp):
        ways = [numbers(node.body), numbers(node.orelse)]
        return None if None in ways else ways[0] + ways[1]
    if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
        return each(lambda one: -one[0], [numbers(node.operand)])
    if isinstance(node, ast.BinOp) and type(node.op) in SUMS:
        return each(lambda two: SUMS[type(node.op)](*two), [numbers(node.left), numbers(node.right)])
    return None


def each(what, parts: list) -> list[float] | None:
    """What `what` makes of every choice of one number from each of `parts`, or None where one cannot be read."""
    return None if None in parts else [what(choice) for choice in itertools.product(*parts)]


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
