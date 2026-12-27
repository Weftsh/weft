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
forms. A list of those forms was tried first. Two reviews found forms it left out, and it refused some that 3.9 reads. So
the checker follows how 3.9 reads the source instead:

- **An f-string is one ordinary string to 3.9**: it ends at the first delimiter that has no backslash before it, whatever
  is in braces, and what is in braces holds no backslash, no comment and no format inside a format's format. An f-string
  for which this does not hold is refused. Nothing lists quotes, line breaks or nesting one by one.
- **A star or a `:=` in an index needs parentheses**: `a[(*b,)]`, not `a[*b]`. The two make the same tree, so the
  innermost open bracket in the source tells them apart. `*args: *Ts` is refused too.

On 120,000 generated f-strings, indexes and statements this gave the answer of CPython 3.9.25 every time, run by 3.9, 3.12,
3.13 and 3.14, except where a newer python3 cannot take the text apart itself: such a file is refused by name.

What parses on 3.9 and fails when it runs is a list, and stays one: `zip(..., strict=...)`; `int.bit_count`;
`itertools.pairwise`; `aiter` / `anext`; `isinstance` / `issubclass` with `X | Y`; type-alias `X | Y`;
`@dataclass(slots=|kw_only=|match_args=...)`; `datetime.UTC`; and `X | Y` in annotations that 3.9 evaluates
(module/class/`def` signatures, not function locals) without `from __future__ import annotations`. Another newer function
of the library still passes on Linux, and `mac.yml` is what finds it. Each refusal names the 3.9-compatible fix. The exact
`zip(..., strict=True)` line that broke the Mac is the first regression test.

## Not chosen

- **Waiting for `mac.yml` alone**: it is unreliable (decision 1011), and a merge does not wait for it.
- **Pinning Linux CI to Python 3.9**: the rest of the machine is fine on a newer interpreter; only the scripts must stay
  portable.
- **Asking a real Python 3.9 in `cargo xtask check`**: it would answer exactly for syntax, but every machine that runs the
  check would first have to fetch one, and it says nothing of the library's newer functions unless the scripts run.
