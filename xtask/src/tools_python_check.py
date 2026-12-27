# Holds every `*.py` under `tools/` to Python 3.9: a Mac's own python3 (decision 1570).
# xtask runs this with `python3 -B -c`; paths relative to the repository root follow as arguments.
from __future__ import annotations

import ast
import sys


def main(paths: list[str]) -> int:
    problems = 0
    for path in paths:
        try:
            source = open(path, encoding="utf-8").read()
        except OSError as error:
            print(f"{path}: cannot be read: {error}")
            problems += 1
            continue
        for line, message in of(path, source):
            print(f"{path}:{line}: {message}")
            problems += 1
    return 1 if problems else 0


def of(path: str, source: str) -> list[tuple[int, str]]:
    try:
        tree = ast.parse(source, filename=path, feature_version=(3, 9))
    except TypeError:
        # Python before 3.8 has no feature_version; parse as that interpreter allows.
        try:
            tree = ast.parse(source, filename=path)
        except SyntaxError as error:
            return [(error.lineno or 1, syntax_message(error))]
    except SyntaxError as error:
        return [(error.lineno or 1, syntax_message(error))]
    return walk(tree, has_future_annotations(tree))


def syntax_message(error: SyntaxError) -> str:
    text = (error.msg or "syntax error").rstrip(".")
    lower = text.lower()
    if "pattern matching" in lower:
        fix = "use if/elif"
    elif "exception group" in lower:
        fix = "use except"
    elif "type statement" in lower:
        fix = "use a TypeAlias assignment"
    else:
        fix = "rewrite it for 3.9"
    return f"{text} is newer than Python 3.9, a Mac's Python: {fix}"


def has_future_annotations(tree: ast.AST) -> bool:
    for node in getattr(tree, "body", []):
        if isinstance(node, ast.ImportFrom) and node.module == "__future__":
            if any(alias.name == "annotations" for alias in node.names):
                return True
        if not isinstance(node, (ast.ImportFrom, ast.Import, ast.Expr)):
            break
        if isinstance(node, ast.Expr) and not isinstance(getattr(node, "value", None), ast.Constant):
            break
    return False


def walk(tree: ast.AST, postponed: bool) -> list[tuple[int, str]]:
    found: list[tuple[int, str]] = []
    for node in ast.walk(tree):
        if isinstance(node, ast.ImportFrom) and node.module == "itertools":
            for alias in node.names:
                if alias.name == "pairwise":
                    found.append((node.lineno, pairwise_message()))
        if isinstance(node, ast.Call):
            found.extend(of_call(node))
        if isinstance(node, ast.Attribute) and node.attr == "bit_count":
            found.append(
                (
                    node.lineno,
                    "int.bit_count is Python 3.10+, a Mac's Python is 3.9: bin(n).count(\"1\")",
                )
            )
        if not postponed:
            for annotation in annotations_of(node):
                for bit_or in bit_ors(annotation):
                    found.append(
                        (
                            bit_or.lineno,
                            "`X | Y` in a runtime-evaluated annotation is Python 3.10+, a Mac's "
                            "Python is 3.9: add `from __future__ import annotations`, or use "
                            "Optional/Union",
                        )
                    )
    return found


def of_call(node: ast.Call) -> list[tuple[int, str]]:
    found: list[tuple[int, str]] = []
    func = node.func
    if isinstance(func, ast.Name) and func.id == "zip":
        if any(keyword.arg == "strict" for keyword in node.keywords):
            found.append(
                (
                    node.lineno,
                    "zip(strict=...) is Python 3.10+, a Mac's Python is 3.9: compare lengths first",
                )
            )
    if isinstance(func, ast.Name) and func.id in {"aiter", "anext"}:
        dunder = "__aiter__" if func.id == "aiter" else "__anext__"
        found.append(
            (
                node.lineno,
                f"{func.id} is Python 3.10+, a Mac's Python is 3.9: use {dunder}()",
            )
        )
    if (
        isinstance(func, ast.Attribute)
        and func.attr == "pairwise"
        and isinstance(func.value, ast.Name)
        and func.value.id == "itertools"
    ):
        found.append((node.lineno, pairwise_message()))
    return found


def pairwise_message() -> str:
    return "itertools.pairwise is Python 3.10+, a Mac's Python is 3.9: zip(xs, xs[1:])"


def annotations_of(node: ast.AST) -> list[ast.AST]:
    out: list[ast.AST] = []
    if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
        for arg in list(node.args.posonlyargs) + list(node.args.args) + list(node.args.kwonlyargs):
            if arg.annotation is not None:
                out.append(arg.annotation)
        if node.args.vararg is not None and node.args.vararg.annotation is not None:
            out.append(node.args.vararg.annotation)
        if node.args.kwarg is not None and node.args.kwarg.annotation is not None:
            out.append(node.args.kwarg.annotation)
        if node.returns is not None:
            out.append(node.returns)
    elif isinstance(node, ast.AnnAssign) and node.annotation is not None:
        out.append(node.annotation)
    return out


def bit_ors(node: ast.AST) -> list[ast.BinOp]:
    found: list[ast.BinOp] = []
    if isinstance(node, ast.BinOp) and isinstance(node.op, ast.BitOr):
        found.append(node)
    for child in ast.iter_child_nodes(node):
        found.extend(bit_ors(child))
    return found


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
