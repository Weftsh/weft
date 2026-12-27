# 1570: Python under `tools/` stays on 3.9, as a Mac's does

Date: 2026-12-27. Status: accepted. Adds to 0208.

## Question

A Mac's own `python3` is 3.9. Linux CI runners are newer. PR #1556's first commit used `zip(..., strict=True)` in
`tools/lib/e2e-env_test.py`, which only the `mac` job could refuse — and that runner was not acquired, so the job was
cancelled and Linux stayed green. The fix landed in e3da1a28. What holds every `*.py` under `tools/` to 3.9 on Linux,
without waiting for a Mac?

## Decision

`cargo xtask check` (through `tools_lib` → `tools_python`) holds every `*.py` under `tools/` to 3.9 on Linux.
`.github/workflows/mac.yml` remains the authority that the scripts actually run on a Mac's own python3.

`ast.parse(..., feature_version=(3, 9))` is best effort: on the python3 CI runs (3.12+), it still accepts some newer
forms. The checker therefore also walks the tree and the source for each form it refuses, with a regression test for
each. PEP 701 f-strings (same outer delimiter — including in a format spec or a nested triple — backslash, comment, or
newline inside `{...}`) are found with `tokenize` `FSTRING_*` tokens, and only on Python 3.12+: on 3.9–3.11 the parser
already refuses them, and `ast.get_source_segment` is wrong for f-string interiors there. Also refused: bare `a[*b]` /
`a[b, *c]` (not `a[(*b,)]`, which 3.9 already allows); `*Ts` in annotations; `zip(..., strict=...)`; `int.bit_count`;
`itertools.pairwise`; `aiter` / `anext`; `isinstance` / `issubclass` with `X | Y`; type-alias `X | Y`;
`@dataclass(slots=|kw_only=|match_args=...)`; `datetime.UTC`; and `X | Y` in annotations that 3.9 evaluates
(module/class/`def` signatures — not function locals) without `from __future__ import annotations`. Each refusal names
the 3.9-compatible fix. The exact `zip(..., strict=True)` line that broke the Mac is the first regression test.

## Not chosen

- **Waiting for `mac.yml` alone**: it is unreliable (decision 1011), and a merge does not wait for it.
- **Pinning Linux CI to Python 3.9**: the rest of the machine is fine on a newer interpreter; only the scripts must stay
  portable.
