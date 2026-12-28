# Holds every `*.py` under `tools/` to Python 3.9: a Mac's own python3 (decision 1570).
# xtask runs this with `python3 -B -c`; paths relative to the repository root follow as arguments.
from __future__ import annotations

import ast
import io
import re
import sys
import tokenize

# Names that make `X | Y` look like a PEP 604 type union, not integer/flag bitwise OR.
TYPE_NAMES = frozenset(
    """
    Any Callable ClassVar Dict Final FrozenSet Iterable Iterator List Literal Mapping None Optional
    Sequence Set Tuple Type Union bool bytearray bytes complex dict float frozenset int list
    memoryview object range set str tuple type
    """.split()
)

DATACLASS_KW = frozenset({"slots", "kw_only", "match_args"})

UNION_MESSAGE = (
    "`X | Y` between types outside an annotation (a type alias, an argument, a default) is Python 3.10+, a Mac's "
    "Python is 3.9: use Optional/Union"
)
ANNOTATION_MESSAGE = (
    "`X | Y` in a runtime-evaluated annotation is Python 3.10+, a Mac's Python is 3.9: add "
    "`from __future__ import annotations`, or use Optional/Union"
)

# Python 3.12 reads an f-string as tokens of its own. Before that it was one string, and the parser of 3.9 to 3.11
# refuses by itself what 3.12 brought.
FSTRING_START = getattr(tokenize, "FSTRING_START", None)
FSTRING_MIDDLE = getattr(tokenize, "FSTRING_MIDDLE", None)
FSTRING_END = getattr(tokenize, "FSTRING_END", None)
FSTRING_MESSAGE = (
    "this f-string needs PEP 701 (Python 3.12+), a Mac's Python is 3.9: inside `{...}` use another "
    "quote than the string's own, and no backslash, comment, line break or format in a format"
)

# A string as 3.9's tokenizer reads it: up to the first delimiter with no backslash before it.
ORDINARY_STRING = re.compile(
    r"""[A-Za-z]*(?:\"{3}(?:[^\\]|\\.)*?\"{3}|'{3}(?:[^\\]|\\.)*?'{3}"""
    r"""|\"(?:[^\n\"\\]|\\.)*\"|'(?:[^\n'\\]|\\.)*')""",
    re.DOTALL,
)


def main(paths: list[str]) -> int:
    problems = 0
    for path in paths:
        try:
            source = open(path, encoding="utf-8").read()
        except OSError as error:
            print(f"{path}: cannot be read: {error}")
            problems += 1
            continue
        try:
            found = of(path, source)
        except (ValueError, MemoryError) as error:
            # CPython's own faults: `f"{x:{y=}}"` in ast, some `=` over two lines in 3.14's tokenize.
            found = [(1, f"this python3 cannot take the file apart ({error!r}): write out what an f-string's `=` does")]
        for line, message in found:
            print(f"{path}:{line}: {message}")
            problems += 1
    return 1 if problems else 0


def of(path: str, source: str) -> list[tuple[int, str]]:
    try:
        tree = ast.parse(source, filename=path, feature_version=(3, 9))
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
    nodes = list(ast.walk(tree))
    found.extend(newer_in_source(source, nodes))
    for node in nodes:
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
        if isinstance(node, ast.arg) and isinstance(node.annotation, ast.Starred):
            found.append(
                (
                    node.lineno,
                    "`*args: *Ts` is Python 3.11+, a Mac's Python is 3.9: annotate without the star",
                )
            )
    if any(isinstance(node, ast.BitOr) for node in nodes):
        found.extend(evaluated_unions(tree, postponed))
    return found


def newer_in_source(source: str, nodes: list[ast.AST]) -> list[tuple[int, str]]:
    """Newer syntax that a newer parser takes under feature_version=(3, 9), told by how 3.9 reads the source."""
    # Not splitlines(): a form feed ends no line for Python.
    lines = source.split("\n")
    starts = [0]
    for line in lines:
        starts.append(starts[-1] + len(line) + 1)

    def offset(at: tuple[int, int]) -> int:
        return starts[at[0] - 1] + at[1]

    found: list[tuple[int, str]] = []
    brackets: list[str] = []
    # The innermost open bracket at each token, by the position `ast` gives (columns in UTF-8 bytes).
    inside: dict[tuple[int, int], str] = {}
    fstrings: list[FString] = []
    # Last two tokens: a gap after `!r` / `!s` / `!a` before `}` or `:` is PEP 701 (3.9 wants them tight).
    before: list[tokenize.TokenInfo] = []
    for token in tokenize.generate_tokens(io.StringIO(source).readline):
        row, column = token.start
        if row <= len(lines):
            inside[(row, len(lines[row - 1][:column].encode()))] = brackets[-1] if brackets else ""
        if (
            fstrings
            and len(before) == 2
            and before[0].type == tokenize.OP
            and before[0].string == "!"
            and before[1].type == tokenize.NAME
            and before[1].string in ("r", "s", "a")
            and (before[1].end != token.start or token.string not in ("}", ":"))
        ):
            found.append((row, FSTRING_MESSAGE))
        before = [*before[-1:], token]
        if token.type == tokenize.OP and token.string in ("(", "[", "{"):
            brackets.append(token.string)
        elif token.type == tokenize.OP and token.string in (")", "]", "}") and brackets:
            brackets.pop()
        elif token.type == FSTRING_START:
            fstrings.append(FString(row, offset(token.start)))
        elif token.type == tokenize.COMMENT and fstrings:
            fstrings[-1].comment = True
        elif token.type == FSTRING_MIDDLE:
            fstrings[-1].literals.append((offset(token.start), offset(token.end)))
        elif token.type == FSTRING_END:
            fstring = fstrings.pop()
            if fstring.is_newer(source, offset(token.end)):
                found.append((fstring.line, FSTRING_MESSAGE))
    for node in nodes:
        if isinstance(node, ast.FormattedValue) and any(fields_in(field.format_spec) for field in fields_in(node.format_spec)):
            found.append((node.lineno, FSTRING_MESSAGE))
        if not isinstance(node, ast.Subscript):
            continue
        for item in node.slice.elts if isinstance(node.slice, ast.Tuple) else [node.slice]:
            if inside.get((item.lineno, item.col_offset)) != "[":
                continue
            if isinstance(item, ast.Starred):
                found.append(
                    (
                        item.lineno,
                        "a[*b] is Python 3.11+, a Mac's Python is 3.9: write the tuple's own "
                        "parentheses, a[(*b,)]",
                    )
                )
            elif isinstance(item, ast.NamedExpr):
                found.append(
                    (
                        item.lineno,
                        "a[x := y] is Python 3.10+, a Mac's Python is 3.9: a[(x := y)]",
                    )
                )
    return found


class FString:
    """One f-string while its tokens are read. Python 3.12 and later alone give those tokens."""

    def __init__(self, line: int, start: int) -> None:
        self.line = line
        self.start = start
        self.literals: list[tuple[int, int]] = []
        self.comment = False

    def is_newer(self, source: str, end: int) -> bool:
        # To 3.9 an f-string is first one ordinary string: it ends at the first delimiter, whatever is in braces.
        ordinary = ORDINARY_STRING.match(source, self.start)
        if ordinary is None or ordinary.end() != end:
            return True
        # Then what is in braces may hold no comment and no backslash, not even in a string of its own.
        at, fields = self.start, []
        for start, stop in self.literals:
            fields.append(source[at:start])
            at = stop
        fields.append(source[at:end])
        return self.comment or any("\\" in field for field in fields)


def fields_in(spec: ast.AST | None) -> list[ast.FormattedValue]:
    return [value for value in getattr(spec, "values", []) if isinstance(value, ast.FormattedValue)]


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


def evaluated_unions(tree: ast.AST, postponed: bool) -> list[tuple[int, str]]:
    """Each line where 3.9 evaluates `X | Y` between types, once.

    In an annotation and as the types of `isinstance` every `|` is one. Elsewhere it may be an integer's or a set's, so
    there `looks_like_type_union` tells. 3.9 evaluates everything but an annotation under
    `from __future__ import annotations`, and one on a function's local.
    """
    found: dict[int, str] = {}
    # A node, whether a function's own body holds it, and what to say of every `|` in it (None: only where it looks like
    # types). A stack and not recursion: a long chain of `+` is nested deeper than Python recurses.
    stack: list[tuple[ast.AST, bool, str | None]] = [(tree, False, None)]
    while stack:
        node, local, union = stack.pop()
        if isinstance(node, ast.BinOp) and isinstance(node.op, ast.BitOr) and (union or looks_like_type_union(node)):
            found.setdefault(node.lineno, union or UNION_MESSAGE)
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            local = True
        elif isinstance(node, ast.ClassDef):
            local = False
        for name, value in ast.iter_fields(node):
            inner = union
            if name in ("annotation", "returns"):
                if postponed or (local and isinstance(node, ast.AnnAssign)):
                    continue
                inner = ANNOTATION_MESSAGE
            if name == "args" and isinstance(node, ast.Call):
                stack.extend((child, local, instance_message(node, child) or inner) for child in value)
            elif isinstance(value, list):
                stack.extend((child, local, inner) for child in value if isinstance(child, ast.AST))
            elif isinstance(value, ast.AST) and value._fields:
                stack.append((value, local, inner))
    return sorted(found.items())


def instance_message(call: ast.Call, child: ast.AST) -> str | None:
    """What to say of a `|` in `child` when it is the types of `isinstance` or `issubclass`."""
    if not isinstance(call.func, ast.Name) or call.func.id not in {"isinstance", "issubclass"}:
        return None
    if call.args[1:2] != [child]:
        return None
    return f"{call.func.id}(..., X | Y) is Python 3.10+, a Mac's Python is 3.9: use a tuple of types, or Union"


def looks_like_type_union(node: ast.AST) -> bool:
    if isinstance(node, ast.BinOp) and isinstance(node.op, ast.BitOr):
        return looks_like_type_union(node.left) or looks_like_type_union(node.right)
    if isinstance(node, ast.Name):
        return node.id in TYPE_NAMES
    if isinstance(node, ast.Constant) and node.value is None:
        return True
    if isinstance(node, ast.Attribute):
        # `typing.Any`, and not `self.set | other.set`.
        return isinstance(node.value, ast.Name) and node.value.id == "typing" and node.attr in TYPE_NAMES
    if isinstance(node, ast.Subscript):
        return looks_like_type_union(node.value)
    return False


def pairwise_message() -> str:
    return "itertools.pairwise is Python 3.10+, a Mac's Python is 3.9: zip(xs, xs[1:])"


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
