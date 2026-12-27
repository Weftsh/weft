use super::shape;
use crate::temp_folder::TempFolder;

fn root_with(file: &str, text: &str) -> TempFolder {
    let root = TempFolder::new("tools-python");
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    root
}

fn refuses(file: &str, text: &str, needle: &str) {
    let root = root_with(file, text);
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{file}: {found:?}");
    assert!(found[0].contains(needle), "{file}: {needle}: {found:?}");
}

fn allows(file: &str, text: &str) {
    let root = root_with(file, text);
    assert_eq!(shape(&root), Vec::<String>::new(), "{file}");
}

/// The line that made `e2e-env_test.py` fail on a Mac and nowhere else (e3da1a28).
#[test]
fn refuses_zip_strict_that_broke_the_mac() {
    let root = root_with(
        "tools/lib/e2e-env_test.py",
        "self.assertEqual(dict(zip(expected, found, strict=True)), expected)\n",
    );
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("tools/lib/e2e-env_test.py:1:"), "{found:?}");
    assert!(found[0].contains("zip(strict=...) is Python 3.10+"), "{found:?}");
    assert!(found[0].contains("compare lengths first"), "{found:?}");
}

#[test]
fn passes_python_39() {
    allows(
        "tools/lib/ok.py",
        concat!(
            "from __future__ import annotations\n",
            "from typing import Optional\n",
            "def hostname(url: str | None) -> Optional[str]:\n",
            "    x: int | str = 1\n",
            "    return dict(zip(['a'], ['b']))\n",
            "flags = 1 | 2\n",
            "f\"{d['a']}\"\n",
            "f\"{x}\\n\"\n",
            "f\"\"\"{d[\"a\"]}\"\"\"\n",
            "a[(*b,)]\n",
        ),
    );
}

#[test]
fn refuses_match_and_runtime_apis() {
    for (file, text, needle) in [
        ("tools/a.py", "match x:\n  case 1: pass\n", "newer than Python 3.9"),
        ("tools/b.py", "def f(x: int | str):\n    return x\n", "runtime-evaluated annotation"),
        ("tools/c.py", "n = (7).bit_count()\n", "int.bit_count"),
        ("tools/d.py", "import itertools\nlist(itertools.pairwise([1, 2]))\n", "itertools.pairwise"),
        ("tools/e.py", "aiter(x)\n", "aiter is Python 3.10+"),
    ] {
        refuses(file, text, needle);
    }
}

/// What `feature_version=(3, 9)` still accepts on the python3 CI runs; the review of #1571.
#[test]
fn refuses_pep701_fstrings_and_starred_forms() {
    for (file, text, needle) in [
        ("tools/f1.py", "print(f\"{row[\"name\"]}\")\n", "PEP 701"),
        ("tools/f2.py", "f\"{'\\n'}\"\n", "PEP 701"),
        ("tools/f3.py", "a[*b] = 1\n", "a[*b] is Python 3.11+"),
        ("tools/f4.py", "def f(*a: *Ts): pass\n", "*Ts in an annotation"),
        // Forms the first JoinedStr walk missed; QA of #1571.
        ("tools/f5.py", "x = 1\nprint(f\"{x # c\n}\")\n", "PEP 701"),
        ("tools/f6.py", "x = 1\nprint(f\"{\nx\n}\")\n", "PEP 701"),
        ("tools/f7.py", "x = 1\nprint(f\"{x:{\"<\"}5}\")\n", "PEP 701"),
        ("tools/f8.py", "print(f\"\"\"{\"\"\"a\"\"\"}\"\"\")\n", "PEP 701"),
    ] {
        refuses(file, text, needle);
    }
    allows("tools/f_ok1.py", "f\"{d['k']}\"\n");
    allows("tools/f_ok2.py", "f\"{x}\\n\"\n");
    allows("tools/f_ok3.py", "f\"\"\"{d[\"k\"]}\"\"\"\n");
    allows("tools/f_ok4.py", "a[(*b,)] = 1\n");
    // Implicit concatenation: the f-string's own quotes, not the preceding string's.
    allows("tools/f_ok5.py", "s = \"a\" f'{d[\"k\"]}'\n");
}

#[test]
fn refuses_runtime_unions_dataclass_and_utc() {
    for (file, text, needle) in [
        ("tools/u1.py", "isinstance(1, int | str)\n", "isinstance(..., X | Y)"),
        ("tools/u2.py", "MaybeStr = str | None\n", "type alias"),
        (
            "tools/u3.py",
            "from dataclasses import dataclass\n@dataclass(slots=True)\nclass C: pass\n",
            "slots",
        ),
        (
            "tools/u4.py",
            "import dataclasses\n@dataclasses.dataclass(kw_only=True)\nclass C: pass\n",
            "kw_only",
        ),
        ("tools/u5.py", "from datetime import UTC\n", "datetime.UTC"),
    ] {
        refuses(file, text, needle);
    }
}

/// Locals' annotations are not evaluated on 3.9; the review of #1571.
#[test]
fn passes_union_on_a_function_local() {
    allows("tools/local.py", "def f():\n    x: int | None = None\n");
}

#[test]
fn passes_the_repos_own_tools_python() {
    // The whole tree: a change to any `tools/**/*.py` must fail this check, and `cargo xtask check` runs it too.
    assert_eq!(shape(crate::own_tree::whole()), Vec::<String>::new());
}
