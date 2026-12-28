use super::{problems_in, shape};
use crate::temp_folder::TempFolder;

/// Flow 88's fence as it stood before #1581: `host` with no load of env.sh.
const OLD_FLOW_88: &str = "\
# 88. The router restarted under traffic

```sh
H=$(host shop6.weft.localhost)       # the address its certificate is for
for i in 1 2 3 4 5; do curl -sk --connect-to $H:443:127.0.0.1:8443 https://$H/slow & done
```
";

#[test]
fn flags_host_before_any_env_sh() {
    let md = "```sh\nH=$(host shop.weft.localhost)\n```\n";
    let found = problems_in("docs/e2e/x.md", md);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("docs/e2e/x.md:2: "), "{found:?}");
    assert!(found[0].contains("$(host …)"), "{found:?}");
    assert!(found[0].contains("source tools/e2e/env.sh"), "{found:?}");
}

#[test]
fn flags_env_sh_only_in_a_later_fence() {
    let md = "\
```sh
H=$(host shop.weft.localhost)
```

```sh
source tools/e2e/env.sh
```
";
    let found = problems_in("docs/e2e/x.md", md);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains(":2:"), "{found:?}");
}

#[test]
fn flags_env_sh_after_the_host_line() {
    let md = "\
```sh
H=$(host shop.weft.localhost)
source tools/e2e/env.sh
```
";
    let found = problems_in("docs/e2e/x.md", md);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains(":2:"), "{found:?}");
}

#[test]
fn walks_commands_on_one_line_in_order() {
    let pass = "```sh\nsource tools/e2e/env.sh; H=$(host shop.weft.localhost)\n```\n";
    assert_eq!(problems_in("docs/e2e/x.md", pass), Vec::<String>::new());

    let fail = "```sh\nH=$(host shop.weft.localhost); source tools/e2e/env.sh\n```\n";
    let found = problems_in("docs/e2e/x.md", fail);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("$(host …)"), "{found:?}");
}

#[test]
fn load_with_glued_separator_or_quotes_still_counts() {
    // QA #1584: these are valid bash and must pass the gate (space before `;` already did).
    for line in [
        r#"source "tools/e2e/env.sh"; H=$(host a)"#,
        r#"source 'tools/e2e/env.sh'; H=$(host a)"#,
        r#"source "$W/tools/e2e/env.sh"; H=$(host a)"#,
        "source tools/e2e/env.sh;H=$(host a)",
        "source tools/e2e/env.sh&&H=$(host a)",
        r#"source "tools/e2e/env.sh"&&H=$(host a)"#,
        ". tools/e2e/env.sh;H=$(host a)",
    ] {
        let md = format!("```sh\n{line}\n```\n");
        assert_eq!(problems_in("docs/e2e/x.md", &md), Vec::<String>::new(), "{line}");
    }
}

#[test]
fn source_inside_a_quoted_string_does_not_load_env() {
    let md = "```sh\necho 'first; source tools/e2e/env.sh'\nH=$(host shop.weft.localhost)\n```\n";
    let found = problems_in("docs/e2e/x.md", md);
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn flags_host_after_do_then_else_brace_bang_and_time() {
    for line in [
        "for h in a b; do host $h; done",
        "if true; then host x; fi",
        "if false; else host x; fi",
        "if host shop.weft.localhost; then true; fi",
        "while host shop.weft.localhost; do true; done",
        "until host shop.weft.localhost; do true; done",
        "{ host shop.weft.localhost; }",
        "! host shop.weft.localhost",
        "time host shop.weft.localhost",
        "A=1 host shop.weft.localhost",
        "echo \"$(true; host shop.weft.localhost)\"",
    ] {
        let md = format!("```sh\n{line}\n```\n");
        let found = problems_in("docs/e2e/x.md", &md);
        assert_eq!(found.len(), 1, "{line} → {found:?}");
        assert!(found[0].contains("host …"), "{line} → {found:?}");
    }
}

#[test]
fn comment_and_quote_boundaries_do_not_false_flag() {
    for line in [
        r#"printf '\'   # $(host a.weft.localhost)"#,
        "echo $# ; echo a#b",
        "curl -H 'Host: shop.weft.localhost' http://127.0.0.1/",
        // `#` inside double quotes is not a comment; `$(host …)` there still runs and is flagged below.
        r#"echo "plain # hash" # $(host only.in.comment)"#,
    ] {
        let md = format!("```sh\n{line}\n```\n");
        assert_eq!(problems_in("docs/e2e/x.md", &md), Vec::<String>::new(), "{line}");
    }
}

#[test]
fn host_inside_double_quotes_still_runs_and_is_flagged() {
    let md = "```sh\necho \"a # $(host shop.weft.localhost)\"\n```\n";
    let found = problems_in("docs/e2e/x.md", md);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("$(host …)"), "{found:?}");
}

#[test]
fn backtick_host_inside_double_quotes_is_flagged() {
    let md = "```sh\ncurl -H \"Host: `host shop.weft.localhost`\" http://127.0.0.1:8080/\n```\n";
    let found = problems_in("docs/e2e/x.md", md);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("`host …`"), "{found:?}");
}

#[test]
fn passes_env_sh_earlier_in_same_fence() {
    let md = "\
```sh
source tools/e2e/env.sh
H=$(host shop.weft.localhost)
```
";
    assert_eq!(problems_in("docs/e2e/x.md", md), Vec::<String>::new());
}

#[test]
fn passes_env_sh_in_an_earlier_fence() {
    let md = "\
```sh
. tools/e2e/env.sh
```

```bash
curl -H \"Host: $(host shop.weft.localhost)\" http://127.0.0.1:8080/
```
";
    assert_eq!(problems_in("docs/e2e/x.md", md), Vec::<String>::new());
}

#[test]
fn passes_weft_env_marker() {
    let md = "\
```sh
# weft-env: continues the shell of flow 87
H=$(host shop6.weft.localhost)
```
";
    assert_eq!(problems_in("docs/e2e/x.md", md), Vec::<String>::new());
}

#[test]
fn passes_host_only_in_a_comment() {
    let md = "\
```sh
# H=$(host shop.weft.localhost)
curl -H 'Host: shop.weft.localhost' http://127.0.0.1:8080/
```
";
    assert_eq!(problems_in("docs/e2e/x.md", md), Vec::<String>::new());
}

#[test]
fn passes_localhost_flag_host_and_host_header_text() {
    for line in [
        "curl http://127.0.0.1:8080/  # shop.weft.localhost",
        "curl --host 127.0.0.1 http://shop.example/",
        "curl -H 'Host: shop.weft.localhost' http://127.0.0.1:8080/",
        r#"curl -H "Host: feature--shop.preview.weft.localhost" http://127.0.0.1:8080/"#,
        "echo localhost; echo hostname",
    ] {
        let md = format!("```sh\n{line}\n```\n");
        assert_eq!(problems_in("docs/e2e/x.md", &md), Vec::<String>::new(), "{line}");
    }
}

#[test]
fn flags_each_command_form_of_host() {
    for (line, form) in [
        ("H=$(host shop.weft.localhost)", "$(host …)"),
        ("curl -H \"Host: $(host shop.weft.localhost)\" http://127.0.0.1:8080/", "$(host …)"),
        ("OUT=`host shop.weft.localhost`", "`host …`"),
        ("host shop.weft.localhost", "host …"),
        ("true; host shop.weft.localhost", "host …"),
    ] {
        let md = format!("```sh\n{line}\n```\n");
        let found = problems_in("docs/e2e/x.md", &md);
        assert_eq!(found.len(), 1, "{line} → {found:?}");
        assert!(found[0].contains(form), "{line} → {found:?}");
    }
}

#[test]
fn regression_flow_88_before_1581_is_refused() {
    let found = problems_in("docs/e2e/88-the-router-restarted-under-traffic.md", OLD_FLOW_88);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("88-the-router-restarted-under-traffic.md:4:")
            && found[0].contains("$(host …)")
            && found[0].contains("source tools/e2e/env.sh"),
        "{found:?}"
    );
}

#[test]
fn fixed_flow_88_shape_passes() {
    let md = "\
```sh
source tools/e2e/env.sh
H=$(host shop6.weft.localhost)
```
";
    assert_eq!(problems_in("docs/e2e/88-the-router-restarted-under-traffic.md", md), Vec::<String>::new());
}

/// Each of these loads the file in bash.
#[test]
fn a_load_is_seen_however_its_path_is_quoted_and_whatever_follows_it() {
    for line in [
        "source tools/e2e/env.sh||exit 1; host a",
        ". tools/e2e/env.sh>/dev/null; host a",
        r#"source "$(git rev-parse --show-toplevel)/tools/e2e/env.sh"; host a"#,
        "source \"$PWD\"/tools/e2e/env.sh; host a",
        "(source tools/e2e/env.sh; host a)",
        "if true; then source tools/e2e/env.sh; fi; host a",
    ] {
        let md = format!("```sh\n{line}\n```\n");
        assert_eq!(problems_in("docs/e2e/x.md", &md), Vec::<String>::new(), "{line}");
    }
}

/// A subshell's functions end with it, and a path that only holds the name is another file.
#[test]
fn a_load_that_does_not_reach_the_call_does_not_count() {
    for line in [
        "(source tools/e2e/env.sh); host a",
        "X=$(source tools/e2e/env.sh; echo $E); host a",
        "source tools/e2e/env.sh.bak; host a",
        "echo source tools/e2e/env.sh; host a",
        r#"source "$(host a)/tools/e2e/env.sh""#,
    ] {
        let md = format!("```sh\n{line}\n```\n");
        let found = problems_in("docs/e2e/x.md", &md);
        assert_eq!(found.len(), 1, "{line} → {found:?}");
    }
}

#[test]
fn accepts_dotted_and_pathed_source_forms() {
    for line in [
        "source tools/e2e/env.sh",
        ". tools/e2e/env.sh",
        "source ./tools/e2e/env.sh",
        r#"source "$PWD/tools/e2e/env.sh""#,
        "tools/e2e/up.sh && source tools/e2e/env.sh",
        "up; . /tmp/x/tools/e2e/env.sh",
    ] {
        let md = format!("```sh\n{line}\nH=$(host shop.weft.localhost)\n```\n");
        assert_eq!(problems_in("docs/e2e/x.md", &md), Vec::<String>::new(), "{line}");
    }
}

#[test]
fn names_file_and_line_and_skips_prose_outside_fences() {
    let md = "\
# note

H=$(host shop.weft.localhost)

```sh
H=$(host shop.weft.localhost)
```
";
    let found = problems_in("docs/e2e/x.md", md);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("docs/e2e/x.md:6: "), "{found:?}");
}

#[test]
fn shape_reads_flows_and_honours_markers() {
    let root = TempFolder::new("e2e-env");
    std::fs::create_dir_all(root.join("docs/e2e")).unwrap();
    std::fs::write(root.join("docs/e2e/88-the-router-restarted-under-traffic.md"), OLD_FLOW_88).unwrap();
    std::fs::write(
        root.join("docs/e2e/87-full-metrics-from-the-router.md"),
        "```sh\n# weft-env: continues the shell of the stack\nH=$(host shop.weft.localhost)\n```\n",
    )
    .unwrap();
    std::fs::write(
        root.join("docs/e2e/152-the-access-tab-makes-a-project-private-or-public.md"),
        "```sh\nsource tools/e2e/env.sh\ncurl -H \"Host: $(host shop.weft.localhost)\" http://127.0.0.1:8080/\n```\n",
    )
    .unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("88-the-router-restarted-under-traffic.md"), "{found:?}");
}

#[test]
fn repo_flows_pass_the_check() {
    let root = crate::own_tree::whole();
    assert_eq!(shape(root), Vec::<String>::new(), "{:?}", shape(root));
}
