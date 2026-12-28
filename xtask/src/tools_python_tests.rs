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

/// What Python 3.9 has no syntax for and a newer parser takes all the same, also with `feature_version=(3, 9)`: the two
/// reviews of #1571, and what a comparison with a real 3.9 added. On a Mac 3.9's own parser refuses them, in its words.
#[test]
fn refuses_syntax_that_only_a_newer_parser_takes() {
    let newer = [
        r#"print(f"{row["name"]}")"#,
        r#"f"{'\n'}""#,
        "print(f\"{x # c\n}\")",
        "print(f'''{x # c\n}''')",
        "print(f\"{\nx\n}\")",
        r#"print(f"{x:{"<"}5}")"#,
        r#"print(f"""{"""a"""}""")"#,
        "print(f'''{x \\\n}''')",
        r#"print(f'{f"{'a'}"}')"#,
        r#"print(f"{x:{y:{z}}}")"#,
        r#"print('a' f"{x["b"]}")"#,
        r#"print(f"{x!r }")"#,
        r#"print(f"{x!r :>4}")"#,
        "print(f\"\"\"{x!r\n}\"\"\")",
        "a[*b] = 1",
        "a[(b), *c, (d)]",
        "a[x := 1]",
        "def f(*a: *Ts): pass",
        "def f(*a: Tuple[*Ts]): pass",
    ];
    let root = TempFolder::new("tools-python");
    std::fs::create_dir_all(root.join("tools")).unwrap();
    for (number, text) in newer.iter().enumerate() {
        std::fs::write(root.join(format!("tools/{number:02}.py")), format!("{text}\n")).unwrap();
    }
    let found = shape(&root);
    let passed: Vec<_> = newer
        .iter()
        .enumerate()
        .filter(|(number, _)| !found.iter().any(|line| line.starts_with(&format!("tools/{number:02}.py:"))))
        .map(|(_, text)| text)
        .collect();
    assert!(passed.is_empty(), "these pass: {passed:#?}");
    assert!(found.iter().all(|line| line.contains("a Mac's Python")), "{found:#?}");
}

/// What 3.9 reads, beside each of those.
#[test]
fn passes_syntax_that_looks_newer() {
    let old = [
        r#"f"{d['k']}""#,
        r#"f"{x}\n""#,
        r#"f"{x:\n}""#,
        r#"f"{d['#']}""#,
        r#"f"""{d["k"]}""""#,
        "f'''{\nx\n}'''",
        r#"'a' f"{d['k']}""#,
        r#"s = "a" f'{d["k"]}'"#,
        r#"'''a''' f'{d["k"]}'"#,
        r#"f"{x:{'<'}{y}}""#,
        r#"f"{x!r}""#,
        r#"f"{x!r:=^4}""#,
        r#"f"{x != y}""#,
        // Format fill `!`, not a conversion — 3.9 reads it; a7034bf false-positive (QA of #1571).
        r#"f"{n:}""#,
        r#"f"{n:!}""#,
        r#"f"{n:!^10}""#,
        r"f'\N{EM DASH}{x}{{}}'",
        "a[(*b,)] = 1",
        "a[(*b, c), d]",
        "a[f(*b)]",
        "a[(x := 1)]",
        "{*a, *b}",
        "def f(x: g(*a)): pass",
        "both = this.set | that.set",
    ];
    allows("tools/ok.py", &format!("{}\n", old.join("\n")));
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

const POSTPONED: &str = "from __future__ import annotations\n";

/// What is said of each text, a file of its own, by one run of the checker: starting python3 takes a Mac a second.
fn found_in_each(texts: &[String]) -> Vec<Vec<String>> {
    let root = TempFolder::new("tools-python");
    std::fs::create_dir_all(root.join("tools")).unwrap();
    for (number, text) in texts.iter().enumerate() {
        std::fs::write(root.join(format!("tools/{number:02}.py")), text).unwrap();
    }
    let found = shape(&root);
    let of = |number| {
        let file = format!("tools/{number:02}.py:");
        found.iter().filter_map(|line| line.strip_prefix(&file)).map(str::to_owned).collect()
    };
    let each: Vec<Vec<String>> = (0..texts.len()).map(of).collect();
    assert_eq!(each.iter().flatten().count(), found.len(), "of no file: {found:?}");
    each
}

/// Each of these raises `TypeError` on CPython 3.9.25, also under the `__future__` import (#1591).
#[test]
fn refuses_a_union_wherever_39_evaluates_it() {
    let texts = [
        "A: TypeAlias = str | None",
        "Rows = list[str | None]",
        "cast(int | str, x)",
        "def f(t=int | str): pass",
        "T = TypeVar(\"T\", bound=int | str)",
        "g = lambda t=int | None: t",
        "class K(List[int | str]): pass",
        "def f():\n  y: int = cast(int | str, 1)",
        "isinstance(x, Mine | Other)",
        // Once a line, however many unions it holds.
        "Rows = dict[int | str | None, str | None]",
    ];
    for before in ["", POSTPONED] {
        let files = texts.map(|text| format!("{before}{text}\n"));
        for (text, found) in files.iter().zip(found_in_each(&files)) {
            assert_eq!(found.len(), 1, "{text}: {found:?}");
            assert!(found[0].starts_with(&format!("{}: ", text.lines().count())), "{text}: {found:?}");
            assert!(found[0].contains("a Mac's Python is 3.9: use "), "{text}: {found:?}");
        }
    }
}

/// An annotation is evaluated in a signature and in a module's or class's own body, once a line, and names its own way out.
#[test]
fn refuses_a_union_in_an_annotation_39_evaluates() {
    let texts = [
        "def f(a: int | str, *b: str | None) -> int | str | None: pass\n",
        "a: Mine | Other = 1\n",
        "def f():\n  class K:\n    a: int | None = None\n",
        "def f():\n  def g(a: int | None): pass\n",
    ];
    for (text, found) in texts.iter().zip(found_in_each(&texts.map(str::to_owned))) {
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert!(found[0].contains("add `from __future__ import annotations`"), "{text}: {found:?}");
    }
    let found = found_in_each(&texts.map(|text| format!("{POSTPONED}{text}")));
    assert!(found.iter().all(Vec::is_empty), "{found:?}");
}

/// What 3.9 runs: integers and flags, a string, and a function local's annotation, which it never evaluates.
#[test]
fn passes_what_only_looks_like_an_evaluated_union() {
    let texts = [
        "x = 1 | 2\n",
        "flags = re.M | re.S\n",
        "cast(\"int | str\", x)\n",
        "def f():\n    x: int | None = None\n",
        "def f():\n  if x:\n    y: list[int | None] = []\n",
        "class K:\n  def f(self):\n    self.a: int | None = 1\n",
    ];
    for before in ["", POSTPONED] {
        let found = found_in_each(&texts.map(|text| format!("{before}{text}")));
        assert!(found.iter().all(Vec::is_empty), "{before}: {found:?}");
    }
}

#[test]
fn passes_the_repos_own_tools_python() {
    // The whole tree: a change to any `tools/**/*.py` must fail this check, and `cargo xtask check` runs it too.
    assert_eq!(shape(crate::own_tree::whole()), Vec::<String>::new());
}
