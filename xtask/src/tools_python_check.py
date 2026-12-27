# Holds every `*.py` under `tools/` to Python 3.9: a Mac's own python3 (decision 1570).
# xtask runs this with `python3 -B -c`; paths relative to the repository root follow as arguments.
from __future__ import annotations

import ast
import io
import sys
import tokenize

# Names that make `X | Y` look like a PEP 604 type union, not integer/flag bitwise OR.
TYPE_NAMES = frozenset(
    {
        "Any",
        "Callable",
        "ClassVar",
        "Dict",
        "Final",
        "FrozenSet",
        "Iterable",
        "Iterator",
        "List",
        "Literal",
        "Mapping",
        "None",
        "Optional",
        "Sequence",
        "Set",
        "Tuple",
        "Type",
        "Union",
        "bool",
        "bytearray",
        "bytes",
        "complex",
        "dict",
        "float",
        "frozenset",
        "int",
        "list",
        "memoryview",
        "object",
        "range",
        "set",
        "str",
        "tuple",
        "type",
    }
)

DATACLASS_KW = frozenset({"slots", "kw_only", "match_args"})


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
    return walk(source, tree, has_future_annotations(tree))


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


def walk(source: str, tree: ast.AST, postponed: bool) -> list[tuple[int, str]]:
    found: list[tuple[int, str]] = []
    found.extend(pep701_fstrings(source, tree))
    for node in ast.walk(tree):
        if isinstance(node, ast.ImportFrom) and node.module == "itertools":
            for alias in node.names:
                if alias.name == "pairwise":
                    found.append((node.lineno, pairwise_message()))
        if isinstance(node, ast.ImportFrom) and node.module == "datetime":
            for alias in node.names:
                if alias.name == "UTC":
                    found.append(
                        (
                            node.lineno,
                            "datetime.UTC is Python 3.11+, a Mac's Python is 3.9: use "
                            "datetime.timezone.utc",
                        )
                    )
        if (
            isinstance(node, ast.Attribute)
            and node.attr == "UTC"
            and isinstance(node.value, ast.Name)
            and node.value.id == "datetime"
        ):
            found.append(
                (
                    node.lineno,
                    "datetime.UTC is Python 3.11+, a Mac's Python is 3.9: use "
                    "datetime.timezone.utc",
                )
            )
        if isinstance(node, ast.Call):
            found.extend(of_call(node))
        if isinstance(node, ast.Attribute) and node.attr == "bit_count":
            found.append(
                (
                    node.lineno,
                    "int.bit_count is Python 3.10+, a Mac's Python is 3.9: bin(n).count(\"1\")",
                )
            )
        if isinstance(node, ast.Subscript) and pep646_subscript(source, node):
            found.append(
                (
                    node.lineno,
                    "a[*b] is Python 3.11+, a Mac's Python is 3.9: index without starring, or "
                    "build the key another way",
                )
            )
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            for annotation in signature_annotations(node):
                if contains_starred(annotation):
                    found.append(
                        (
                            annotation.lineno,
                            "*Ts in an annotation is Python 3.11+, a Mac's Python is 3.9: "
                            "annotate without the star, or use typing constructs 3.9 has",
                        )
                    )
        if isinstance(node, ast.Assign):
            found.extend(of_type_alias(node))
    if not postponed:
        for annotation in runtime_evaluated_annotations(tree):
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


def pep701_fstrings(source: str, tree: ast.AST) -> list[tuple[int, str]]:
    """Reject f-string forms PEP 701 added that still parse under feature_version=(3, 9)."""
    found: list[tuple[int, str]] = []
    message = (
        "this f-string needs PEP 701 (Python 3.12+), a Mac's Python is 3.9: use a different "
        "quote inside `{...}`, avoid backslashes, comments and newlines in the expression"
    )
    for node in ast.walk(tree):
        if not isinstance(node, ast.JoinedStr):
            continue
        segment = ast.get_source_segment(source, node)
        if segment is None:
            continue
        quote, triple = fstring_delimiter(segment)
        if quote is None:
            continue
        for child in node.values:
            if not isinstance(child, ast.FormattedValue):
                continue
            expr = ast.get_source_segment(source, child.value)
            if expr is None:
                continue
            if "\\" in expr:
                found.append((child.lineno, message))
                continue
            if not triple and quote in expr:
                found.append((child.lineno, message))
                continue
            if not triple and "\n" in expr:
                found.append((child.lineno, message))
                continue
            if expression_has_comment(expr):
                found.append((child.lineno, message))
    return found


def fstring_delimiter(segment: str) -> tuple[str | None, bool]:
    i = 0
    while i < len(segment) and segment[i] in "fFrRbBuU":
        i += 1
    if i >= len(segment):
        return None, False
    if segment.startswith('"""', i) or segment.startswith("'''", i):
        return segment[i : i + 3], True
    if segment[i] in "\"'":
        return segment[i], False
    return None, False


def expression_has_comment(expr: str) -> bool:
    try:
        for tok in tokenize.generate_tokens(io.StringIO(expr).readline):
            if tok.type == tokenize.COMMENT:
                return True
    except tokenize.TokenError:
        return True
    return False


def pep646_subscript(source: str, node: ast.Subscript) -> bool:
    """True for `a[*b]` / `a[b, *c]`. False for `a[(*b,)]`, which 3.9 already allows."""
    if not starred_slice(node.slice):
        return False
    full = ast.get_source_segment(source, node)
    if full is None:
        return True
    start, end = full.find("["), full.rfind("]")
    if start < 0 or end < 0 or end <= start:
        return True
    return bare_star_unpack(full[start + 1 : end])


def starred_slice(slice_node: ast.AST) -> bool:
    if isinstance(slice_node, ast.Starred):
        return True
    return isinstance(slice_node, ast.Tuple) and any(
        isinstance(elt, ast.Starred) for elt in slice_node.elts
    )


def bare_star_unpack(inside: str) -> bool:
    """A `*` that unpacks at the top level of a subscript, not `b*c` or `(*b,)`."""
    try:
        tokens = list(tokenize.generate_tokens(io.StringIO(inside).readline))
    except tokenize.TokenError:
        return True
    depth = 0
    expect_operand = True
    for tok in tokens:
        if tok.type in (
            tokenize.NL,
            tokenize.NEWLINE,
            tokenize.INDENT,
            tokenize.DEDENT,
            tokenize.ENCODING,
            tokenize.ENDMARKER,
            tokenize.COMMENT,
        ):
            continue
        if tok.type == tokenize.OP:
            if tok.string in "([{":
                depth += 1
                expect_operand = True
            elif tok.string in ")]}":
                depth = max(0, depth - 1)
                expect_operand = False
            elif tok.string == "," and depth == 0:
                expect_operand = True
            elif tok.string == "*" and depth == 0 and expect_operand:
                return True
            else:
                expect_operand = True
            continue
        expect_operand = False
    return False


def contains_starred(node: ast.AST) -> bool:
    return any(isinstance(child, ast.Starred) for child in ast.walk(node))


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
    if isinstance(func, ast.Name) and func.id in {"isinstance", "issubclass"} and len(node.args) >= 2:
        if bit_ors(node.args[1]):
            found.append(
                (
                    node.lineno,
                    f"{func.id}(..., X | Y) is Python 3.10+, a Mac's Python is 3.9: use a tuple "
                    "of types, or Union",
                )
            )
    if is_dataclass_call(func):
        for keyword in node.keywords:
            if keyword.arg in DATACLASS_KW:
                found.append(
                    (
                        node.lineno,
                        f"@dataclass({keyword.arg}=...) is Python 3.10+, a Mac's Python is 3.9: "
                        "drop that keyword, or set the field another way",
                    )
                )
    return found


def is_dataclass_call(func: ast.AST) -> bool:
    if isinstance(func, ast.Name) and func.id == "dataclass":
        return True
    return isinstance(func, ast.Attribute) and func.attr == "dataclass"


def of_type_alias(node: ast.Assign) -> list[tuple[int, str]]:
    if not isinstance(node.value, ast.BinOp) or not isinstance(node.value.op, ast.BitOr):
        return []
    if not looks_like_type_union(node.value):
        return []
    return [
        (
            node.lineno,
            "`X | Y` as a type alias is Python 3.10+, a Mac's Python is 3.9: use Optional/Union",
        )
    ]


def looks_like_type_union(node: ast.AST) -> bool:
    if isinstance(node, ast.BinOp) and isinstance(node.op, ast.BitOr):
        return looks_like_type_union(node.left) or looks_like_type_union(node.right)
    if isinstance(node, ast.Name):
        return node.id in TYPE_NAMES
    if isinstance(node, ast.Constant) and node.value is None:
        return True
    if isinstance(node, ast.Attribute):
        return node.attr in TYPE_NAMES
    if isinstance(node, ast.Subscript):
        return looks_like_type_union(node.value)
    return False


def pairwise_message() -> str:
    return "itertools.pairwise is Python 3.10+, a Mac's Python is 3.9: zip(xs, xs[1:])"


def runtime_evaluated_annotations(tree: ast.AST) -> list[ast.AST]:
    """Annotations 3.9 evaluates without `from __future__ import annotations`.

    Module and class body `AnnAssign`, and function signatures/returns. Not annotations on
    locals inside a function: those are not evaluated at runtime on 3.9.
    """
    out: list[ast.AST] = []

    def body(stmts: list[ast.stmt], in_function: bool) -> None:
        for stmt in stmts:
            if isinstance(stmt, (ast.FunctionDef, ast.AsyncFunctionDef)):
                out.extend(signature_annotations(stmt))
                body(stmt.body, True)
            elif isinstance(stmt, ast.ClassDef):
                body(stmt.body, False)
            elif isinstance(stmt, ast.AnnAssign) and stmt.annotation is not None and not in_function:
                out.append(stmt.annotation)
            else:
                for nested in nested_bodies(stmt):
                    body(nested, in_function)

    body(list(getattr(tree, "body", [])), False)
    return out


def signature_annotations(node: ast.FunctionDef | ast.AsyncFunctionDef) -> list[ast.AST]:
    out: list[ast.AST] = []
    for arg in list(node.args.posonlyargs) + list(node.args.args) + list(node.args.kwonlyargs):
        if arg.annotation is not None:
            out.append(arg.annotation)
    if node.args.vararg is not None and node.args.vararg.annotation is not None:
        out.append(node.args.vararg.annotation)
    if node.args.kwarg is not None and node.args.kwarg.annotation is not None:
        out.append(node.args.kwarg.annotation)
    if node.returns is not None:
        out.append(node.returns)
    return out


def nested_bodies(stmt: ast.stmt) -> list[list[ast.stmt]]:
    if isinstance(stmt, (ast.If, ast.While)):
        return [stmt.body, stmt.orelse]
    if isinstance(stmt, (ast.For, ast.AsyncFor)):
        return [stmt.body, stmt.orelse]
    if isinstance(stmt, (ast.With, ast.AsyncWith)):
        return [stmt.body]
    if isinstance(stmt, ast.Try):
        bodies = [stmt.body, stmt.orelse, stmt.finalbody]
        bodies.extend(handler.body for handler in stmt.handlers)
        return bodies
    return []


def bit_ors(node: ast.AST) -> list[ast.BinOp]:
    found: list[ast.BinOp] = []
    if isinstance(node, ast.BinOp) and isinstance(node.op, ast.BitOr):
        found.append(node)
    for child in ast.iter_child_nodes(node):
        found.extend(bit_ors(child))
    return found


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
