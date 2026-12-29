//! The README and the guides show commands a reader copies: each must be one this CLI takes, so a renamed command or flag
//! is refused where it is renamed. A guide is read because it stands in `docs/`, not because it is named here.

use std::path::Path;

use clap::error::{ContextKind, ContextValue, ErrorKind};

use crate::typed::command_line;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// The one place where a reader has the source and may have no `weft` command yet.
const FROM_SOURCE: (&str, &str) = ("docs/self-hosting.md", "## From the source");

/// A command as a text shows it.
#[derive(Debug)]
pub(crate) struct Shown {
    line: usize,
    pub(crate) text: String,
    /// It stands in a fenced block, to be copied whole. In a sentence a command may be only named.
    fenced: bool,
}

impl Shown {
    /// What a shell would hand the CLI, a value standing for each placeholder.
    pub(crate) fn words(&self) -> Vec<String> {
        words(&self.text)
    }

    /// Why this CLI does not take it, if it does not.
    fn refused(&self) -> Option<String> {
        let words = self.words();
        let error = command_line(&words).err()?;
        let asks_for_help = matches!(error.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion);
        if asks_for_help || (!self.fenced && only_named(&error, &words)) {
            return None;
        }
        Some(match error.kind() {
            // Its first line is what the group is for, not what is wrong.
            ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => "error: no subcommand is given".to_owned(),
            _ => error.to_string().lines().next().unwrap_or_default().to_owned(),
        })
    }
}

/// Whether nothing is wrong but what is left out: arguments, a subcommand, or the value of the flag it ends in.
fn only_named(error: &clap::Error, words: &[String]) -> bool {
    match error.kind() {
        ErrorKind::MissingRequiredArgument
        | ErrorKind::MissingSubcommand
        | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => true,
        // "--folder <DIR>", with nothing given. Words after the flag are ones clap has not come to yet.
        ErrorKind::InvalidValue => {
            let said = |kind| match error.get(kind) {
                Some(ContextValue::String(said)) => said.as_str(),
                _ => "?",
            };
            said(ContextKind::InvalidValue).is_empty()
                && said(ContextKind::InvalidArg).split_whitespace().next() == words.last().map(String::as_str)
        }
        _ => false,
    }
}

/// The first command in `text` as a shell splits it: up to a pipe, `&`, `;`, `>` or a comment, without the variables
/// set for it (`NAME=value weft …`).
fn words(text: &str) -> Vec<String> {
    first_command(text).0
}

/// The words of the first command in `text`, and whether it is over before `text` is.
fn first_command(text: &str) -> (Vec<String>, bool) {
    let (mut words, mut word, mut quote) = (Vec::new(), None::<String>, None);
    let (mut sets_a_variable, mut over) = (false, false);
    let mut rest = text.chars();
    while let Some(c) = rest.next().filter(|_| !over) {
        let before =
            text.strip_suffix(rest.as_str()).and_then(|read| read.strip_suffix(c)).unwrap_or_default();
        // What touches `c`, with its quotes: `"2"` is no number to a shell, and `"A"=` sets nothing.
        let touches = before.rsplit(char::is_whitespace).next().unwrap_or_default();
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (None, '"' | '\'' | '`') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            // `$(cat <file> | head)`: a value too, and what is in it is no end of this command.
            (None | Some('"'), '$') if rest.as_str().starts_with('(') => {
                let mut open = 0;
                rest.by_ref().find(|c| {
                    open += i32::from(*c == '(') - i32::from(*c == ')');
                    open == 0
                });
                word.get_or_insert_default().push('1');
            }
            // `<id>`, `<a preview's id>`: a number, which is a name too.
            (None, '<') if rest.as_str().starts_with(char::is_alphabetic) && rest.as_str().contains('>') => {
                rest.by_ref().find(|c| *c == '>');
                word.get_or_insert_default().push('1');
            }
            // `2>&1`: which output goes elsewhere, and no argument.
            (None, '>' | '<') if !touches.is_empty() && touches.chars().all(|c| c.is_ascii_digit()) => {
                (word, over) = (None, true);
            }
            (None, '|' | '&' | ';' | '>' | '<') => over = true,
            (None, '#') if word.is_none() => over = true,
            (None, _) if c.is_whitespace() => {
                words.extend(word.take().filter(|_| !std::mem::take(&mut sets_a_variable)));
            }
            (None, '=') if words.is_empty() && is_a_name(touches) => {
                sets_a_variable = true;
                word.get_or_insert_default().push(c);
            }
            // `[--user deploy]`: a part that may be left out.
            (None, '[') if word.is_none() => {}
            (None, ']') if text.contains(" [") => {}
            // Any other, and all that is quoted.
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word.filter(|_| !sets_a_variable));
    (words, over)
}

/// Whether a shell takes `text` for the name of a variable.
fn is_a_name(text: &str) -> bool {
    !text.starts_with(|c: char| c.is_ascii_digit())
        && !text.is_empty()
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether `text` runs `weft`, and does not only name the program.
fn runs_weft(text: &str) -> bool {
    text != "weft" && words(text).first().is_some_and(|program| program == "weft")
}

/// Whether the line after `text`, which ended in a backslash, is still of its first command, and that may be `weft`.
/// Any other line is read by itself, so that nothing before a command hides it.
fn goes_on(text: &str) -> bool {
    let (words, over) = first_command(text);
    !over && words.first().is_none_or(|program| program == "weft")
}

/// Every command `markdown` shows: a line of a fenced block that runs `weft`, with those it goes on in, and each
/// `weft …` in backticks in the text.
pub(crate) fn shown(markdown: &str) -> Vec<Shown> {
    let (mut shown, mut fence, mut paragraph) = (Vec::new(), None, Vec::new());
    let mut lines = (1..).zip(markdown.lines().map(str::trim)).peekable();
    while let Some((line, text)) = lines.next() {
        let marker = ["```", "~~~"].into_iter().find(|marker| text.starts_with(marker));
        if marker.is_some() && (fence.is_none() || fence == marker) {
            fence = if fence.is_none() { marker } else { None };
            in_sentences(&std::mem::take(&mut paragraph), &mut shown);
        } else if fence.is_none() {
            paragraph.push((line, text));
            if text.is_empty() {
                in_sentences(&std::mem::take(&mut paragraph), &mut shown);
            }
        } else {
            let mut command = text.to_owned();
            while let Some(so_far) = command.strip_suffix('\\').filter(|so_far| goes_on(so_far)) {
                // Not past the end of the block.
                let next = lines.next_if(|(_, next)| fence.is_none_or(|marker| !next.starts_with(marker)));
                command = format!("{so_far}{}", next.map_or("", |(_, next)| next));
            }
            if runs_weft(&command) {
                shown.push(Shown { line, text: command, fenced: true });
            }
        }
    }
    in_sentences(&paragraph, &mut shown);
    shown
}

/// The commands between backticks in one paragraph, whose lines may break inside one.
fn in_sentences(paragraph: &[(usize, &str)], shown: &mut Vec<Shown>) {
    let Some((first, _)) = paragraph.first() else { return };
    let text = paragraph.iter().map(|(_, text)| *text).collect::<Vec<_>>().join("\n");
    let mut line = *first;
    for (at, part) in text.split('`').enumerate() {
        if at % 2 == 1 && runs_weft(part) {
            shown.push(Shown { line, text: part.replace('\n', " "), fenced: false });
        }
        line += part.matches('\n').count();
    }
}

/// The lines where `cargo run` starts the CLI, but those under `## From the source`.
fn run_from_source(file: &str, markdown: &str) -> Vec<usize> {
    let mut section = "";
    let mut words = Vec::new();
    for (line, text) in (1..).zip(markdown.lines()) {
        if text.starts_with("## ") {
            section = text;
        }
        if (file, section) != FROM_SOURCE {
            let ends = |c: char| c.is_whitespace() || "`'\"=".contains(c);
            words.extend(text.split(ends).filter(|word| !word.is_empty()).map(|word| (line, word)));
        }
    }
    let cargo_run = |pair: &[(usize, &str)]| matches!(pair, [(_, "cargo"), (_, "run" | "r")]);
    let starts = words.windows(2).enumerate().filter(|(_, pair)| cargo_run(pair)).map(|(at, _)| at);
    let of_the_cli = |at: &usize| {
        let mut args =
            words.iter().skip(at + 2).take(8).map(|(_, word)| *word).take_while(|word| *word != "--");
        args.any(|word| matches!(word, "weft-cli" | "weft" | "bins/cli" | "bins/cli/Cargo.toml"))
    };
    starts.filter(of_the_cli).filter_map(|at| words.get(at)).map(|(line, _)| *line).collect()
}

/// What is wrong with the commands `file` shows, each with where it stands.
fn refusals(file: &str, markdown: &str) -> Vec<String> {
    let unknown = shown(markdown).into_iter().filter_map(|shown| {
        shown.refused().map(|why| format!("{file}:{}: `{}`: {why}", shown.line, shown.text))
    });
    let from_source = run_from_source(file, markdown).into_iter().map(|line| {
        format!("{file}:{line}: `cargo run` of the CLI: write `weft …`, a reader here has no source")
    });
    unknown.chain(from_source).collect()
}

/// `README.md`, the app SDK's, and every guide directly in `docs/`.
fn guides() -> Vec<String> {
    let docs = std::fs::read_dir(Path::new(ROOT).join("docs")).unwrap();
    let names = docs.map(|entry| format!("docs/{}", entry.unwrap().file_name().to_string_lossy()));
    let mut guides: Vec<_> = names.filter(|name| name.ends_with(".md")).collect();
    guides.sort();
    guides.extend(["README.md".to_owned(), "web/app-sdk/README.md".to_owned()]);
    guides
}

#[test]
fn every_command_the_readme_and_the_guides_show_is_one_this_cli_takes() {
    let (mut fenced, mut named, mut wrong) = (0, 0, Vec::new());
    for file in guides() {
        let markdown = std::fs::read_to_string(Path::new(ROOT).join(&file)).unwrap();
        let (whole, in_text): (Vec<_>, Vec<_>) = shown(&markdown).into_iter().partition(|shown| shown.fenced);
        (fenced, named) = (fenced + whole.len(), named + in_text.len());
        wrong.extend(refusals(&file, &markdown));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(fenced > 15 && named > 150, "the reader finds too few: {fenced} in blocks, {named} in the text");
}

fn sentence(command: &str) -> Vec<String> {
    refusals("a.md", &format!("Run `{command}` first."))
}

fn block(command: &str) -> Vec<String> {
    refusals("a.md", &format!("Run:\n\n```sh\n{command}\n```\n"))
}

#[test]
fn refuses_a_command_or_a_flag_that_is_not_there_and_says_where() {
    let said = "a.md:4: `weft deploi shop`: error: unrecognized subcommand 'deploi'";
    assert_eq!(block("weft deploi shop"), [said]);
    for unknown in [
        "weft deploi",
        "weft servers conect",
        "weft deploy shop --brnch x",
        // Wrong beside something left out, which alone would pass.
        "weft servers connect --usr deploy",
        "weft deploy --folder --brnch",
        "weft blobs --brnch",
        // Taken for the variable's value, unless looked at as the command does.
        "weft env set shop KEY --dry-rn",
    ] {
        assert_eq!(sentence(unknown).len(), 1, "{unknown}: {:?}", sentence(unknown));
        assert_eq!(block(unknown).len(), 1, "{unknown}: {:?}", block(unknown));
    }
}

#[test]
fn reads_a_command_that_breaks_across_two_lines() {
    assert_eq!(block("weft deploy shop \\\n  --branch feature/login   # a preview"), [""; 0]);
    let said = "a.md:4: `weft deploy shop --brnch x`: error: unexpected argument '--brnch' found";
    assert_eq!(block("weft deploy shop \\\n--brnch x"), [said]);
    assert_eq!(
        refusals("a.md", "One.\nTwo `weft\ndeploy shop` three `weft deploy\nshop --brnch x`.").len(),
        1
    );
    let broken = refusals("a.md", "One.\nTwo `weft servers\nconect` three.");
    assert_eq!(broken, ["a.md:2: `weft servers conect`: error: unrecognized subcommand 'conect'"]);
    // Each of these ends its command, or runs another program: the line after it is read by itself.
    let ends = ["cd a &&", "echo k |", "sleep 5;", "# run", "A=1;", "A=1 # b", "npx a"];
    for before in ends {
        assert_eq!(block(&format!("{before} \\\nweft deploi")).len(), 1, "{before}");
        assert_eq!(block(&format!("{before} \\\nweft deploy shop")), [""; 0], "{before}");
    }
    assert_eq!(block("weft deploy shop && \\\nweft deploi").len(), 1);
    // A backtick left open ends with its paragraph, and hides nothing after it.
    assert_eq!(refusals("a.md", "One ` alone.\n\nThen `weft deploi`.").len(), 1);
}

#[test]
fn ends_a_command_where_a_shell_does_and_keeps_what_is_quoted() {
    for taken in [
        "weft servers install-script <id> | ssh -p 2222 deploy@<host> sudo -n bash",
        "weft deploy shop && echo --brnch",
        "weft env pull shop --environment preview > .env",
        "weft deploy shop # --brnch",
        "weft logs shop 2>&1",
        "weft logs shop 2>errors.txt",
        "weft run shop \"npx prisma migrate deploy | tee --log # all\"",
        "weft env set shop KEY \"\" --only --environment production",
    ] {
        assert_eq!(block(taken), [""; 0]);
        assert_eq!(sentence(taken), [""; 0]);
    }
    assert_eq!(words("weft run shop 'a | b' c#d | e"), ["weft", "run", "shop", "a | b", "c#d"]);
}

#[test]
fn a_number_is_no_argument_only_where_it_touches_what_it_redirects() {
    for (shown, last) in [("3 2>&1", "3"), ("2 > a", "2"), ("'2'>a", "2"), ("a2>b", "a2"), ("<id>>a", "1")] {
        assert_eq!(words(&format!("weft logs {shown}")), ["weft", "logs", last], "{shown}");
    }
    assert_eq!(block("weft logs shop 2 > errors.txt").len(), 1);
}

#[test]
fn reads_a_command_behind_the_variables_set_for_it() {
    let said = "a.md:4: `HCLOUD_TOKEN=... weft deploi`: error: unrecognized subcommand 'deploi'";
    assert_eq!(block("HCLOUD_TOKEN=... weft deploi"), [said]);
    for set in ["HCLOUD_TOKEN=...", "A=1 _b2='two words'", "A=", "A=<token>", "A=b=c", "A=1 \\\n "] {
        for (command, wrong) in [("weft deploi", 1), ("weft deploy shop", 0)] {
            let shown = format!("{set} {command}");
            assert_eq!(block(&shown).len(), wrong, "{shown}: {:?}", block(&shown));
            // In a sentence a line ends without a backslash.
            let shown = shown.replace('\\', "");
            assert_eq!(sentence(&shown).len(), wrong, "{shown}: {:?}", sentence(&shown));
        }
    }
    for value in ["$(sudo cat /a)", "\"$(cat \"a b\" | head)\"", "$(a $(b c); d)", "`cat /a | head`"] {
        assert_eq!(block(&format!("A={value} weft deploi")).len(), 1, "{value}");
        assert_eq!(block(&format!("A={value} weft deploy shop")), [""; 0], "{value}");
    }
    for other in [
        "A=1",
        "A=$(weft deploi)",
        "A=weft",
        "A=1; weft",
        "A='1 weft deploi'",
        "A=1 npx weft deploi",
        "2=1 weft deploi",
    ] {
        assert_eq!(block(other), [""; 0]);
        assert_eq!(sentence(other), [""; 0]);
    }
    assert_eq!(words("weft logs $(cat a | b) --x"), ["weft", "logs", "1", "--x"]);
    assert_eq!(words("A=1 weft run shop B=2"), ["weft", "run", "shop", "B=2"]);
    // A backslash that ends a block does not hide what comes after it.
    assert_eq!(refusals("a.md", "```\nnpx a \\\n```\n\n`weft deploi`").len(), 1);
}

#[test]
fn a_placeholder_is_a_value_and_brackets_hold_a_part_that_may_be_left_out() {
    let shown = "weft promote shop <a preview's id> <team>/<project> [--user deploy]";
    assert_eq!(words(shown), ["weft", "promote", "shop", "1", "1/1", "--user", "deploy"]);
    assert_eq!(block("weft projects update shop --memory-production <MB>"), [""; 0]);
    assert_eq!(block("weft servers connect <host> [--user deploy]"), [""; 0]);
    assert_eq!(block("weft servers connect <host> [--usr deploy]").len(), 1);
}

#[test]
fn a_command_may_be_only_named_in_a_sentence_and_not_in_a_block() {
    for name in ["weft servers connect", "weft deploy --folder", "weft blobs", "weft env set"] {
        assert_eq!(sentence(name), [""; 0]);
        assert_eq!(block(name).len(), 1, "{name}");
    }
    assert_eq!(block("weft blobs"), ["a.md:4: `weft blobs`: error: no subcommand is given"]);
    assert_eq!(block("weft --help"), [""; 0]);
    // A program's name, or code, is no command.
    assert_eq!(refusals("a.md", "`weft`, `weft.sh`, `weft-agent` and `weft({ token })`"), [""; 0]);
}

#[test]
fn the_cli_is_run_from_the_source_only_where_the_reader_has_it() {
    let (file, section) = FROM_SOURCE;
    let run = "`cargo run -p weft-cli -- members add <login>`";
    assert_eq!(refusals(file, &format!("{section}\n\n{run}")), [""; 0]);
    let elsewhere = refusals(file, &format!("{section}\n\n## Sign-in\n\nAs {run}."));
    assert_eq!(elsewhere.len(), 1);
    assert!(
        elsewhere.iter().all(|said| said.starts_with("docs/self-hosting.md:5: `cargo run`")),
        "{elsewhere:?}"
    );
    for other in [
        run,
        "`cargo run\n-p weft-cli`",
        "cargo run --release --package=weft-cli -- deploy",
        "cargo run --bin weft deploy",
    ] {
        assert_eq!(refusals("docs/guide.md", &format!("{section}\n\n{other}")).len(), 1, "{other}");
    }
    assert_eq!(refusals("docs/guide.md", "`cargo run -p weft-agent -- weft`"), [""; 0]);
}
