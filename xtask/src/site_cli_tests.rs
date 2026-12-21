use super::{commands_from_args, problems_in, shape, to_kebab};
use std::collections::BTreeSet;
use std::path::Path;

#[test]
fn kebab_matches_clap_subcommand_names() {
    assert_eq!(to_kebab("Deploy"), "deploy");
    assert_eq!(to_kebab("ShareLinks"), "share-links");
    assert_eq!(to_kebab("AppKey"), "app-key");
    assert_eq!(to_kebab("Mcp"), "mcp");
    assert_eq!(to_kebab("ProtectProduction"), "protect-production");
}

#[test]
fn reads_command_enum_names_and_aliases() {
    let source = r#"
        pub enum Command {
            /// deploy a branch
            Deploy(DeployArgs),
            #[command(subcommand)]
            Projects(ProjectsCommand),
            #[command(name = "who-am-i", alias = "me")]
            Whoami,
        }
        pub enum Other { IgnoreThis }
    "#;
    let names = commands_from_args(source).unwrap();
    assert!(names.contains("deploy"));
    assert!(names.contains("projects"));
    assert!(names.contains("who-am-i"));
    assert!(names.contains("me"));
    assert!(!names.contains("whoami"));
    assert!(!names.contains("ignore-this"));
}

#[test]
fn ignores_arg_attrs_inside_struct_variants() {
    // Verbatim shape of a field alias leaking past Command (review #89): must not become a subcommand.
    let source = r#"
        pub enum Command {
            Logs {
                #[arg(long, alias = "tail")]
                follow: bool,
                #[arg(long = "dockerfile", name = "not-a-command")]
                path: Option<String>,
            },
            #[command(name = "deploy")]
            Deploy(DeployArgs),
        }
    "#;
    let names = commands_from_args(source).unwrap();
    assert!(names.contains("deploy"), "{names:?}");
    assert!(names.contains("logs"), "{names:?}");
    assert!(!names.contains("tail"), "{names:?}");
    assert!(!names.contains("not-a-command"), "{names:?}");
}

#[test]
fn accepts_weft_deploy_and_refuses_weft_up() {
    let commands: BTreeSet<String> = ["deploy", "projects", "mcp"].into_iter().map(str::to_owned).collect();
    assert!(problems_in("page.astro", "Then run `weft deploy shop --branch main`.", &commands).is_empty());
    assert!(problems_in("llms.ts", r#"server (\`weft mcp\`)."#, &commands).is_empty());
    let bad = problems_in("quick.ts", "Quick start: `weft up`", &commands);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].contains("`weft up`"), "{bad:?}");
    let prompt_bad = problems_in("sh.md", "$ weft up", &commands);
    assert!(prompt_bad.iter().any(|p| p.contains("`weft up`")), "{prompt_bad:?}");
}

#[test]
fn refuses_weft_up_in_ts_string_array_like_starter() {
    // Verbatim PR #88 starter.ts Quick-start shape: commands held as double-quoted strings.
    let commands: BTreeSet<String> = ["deploy", "login", "projects"].into_iter().map(str::to_owned).collect();
    let starter = r#"
  commands: [
    "weft login",
    "weft projects create shop --repo acme/shop",
    "weft up",
    "weft deploy shop --branch main",
  ],
"#;
    let bad = problems_in("web/site/src/starter.ts", starter, &commands);
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].contains("`weft up` is not a top-level"), "{bad:?}");
    // Single-quoted form too.
    let single = problems_in("quick.ts", "  'weft up',", &commands);
    assert_eq!(single.len(), 1, "{single:?}");
    assert!(single[0].contains("`weft up` is not a top-level"), "{single:?}");
}

#[test]
fn ignores_prose_flags_placeholders_and_bare_product_copy() {
    let commands: BTreeSet<String> = ["deploy"].into_iter().map(str::to_owned).collect();
    let text = r#"
        In weaving, the weft is the thread carried across the warp.
        Weft does not run your code; `Weft hosted` is product copy, not a CLI call.
        "In weaving, the weft is the thread"
        "Weft is $5/mo"
        .loom .weft path { stroke: currentColor; }
        Try `weft --help` or `weft --version`.
        Syntax: `weft <subcommand>` then args.
        Prompt form still counts: $ weft deploy shop
    "#;
    assert_eq!(problems_in("content.ts", text, &commands), Vec::<String>::new());
}

#[test]
fn repo_args_rs_lists_deploy_not_up() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let source = std::fs::read_to_string(root.join("bins/cli/src/args.rs")).unwrap();
    let names = commands_from_args(&source).unwrap();
    assert!(names.contains("deploy"), "{names:?}");
    assert!(names.contains("projects"), "{names:?}");
    assert!(names.contains("mcp"), "{names:?}");
    assert!(!names.contains("up"), "{names:?}");
}

#[test]
fn repo_site_src_passes_the_cli_subcommand_gate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert_eq!(shape(&root), Vec::<String>::new(), "{:?}", shape(&root));
}
