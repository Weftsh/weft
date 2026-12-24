//! Whether what a visitor sends a function is counted before it is read. One process runs every function of a project, so
//! a body read into its memory with no limit is one visitor's to fill for all of them (decision 0233). Asked of the
//! scripts Weft writes beside a build, which call people's functions and read bodies for them.

use std::path::Path;

/// What reads a whole body at once, whoever's it is: `await request.json()`.
const WHOLE: [&str; 6] = [".arrayBuffer()", ".blob()", ".bytes()", ".formData()", ".json()", ".text()"];
/// What takes a request's body piece by piece.
const PIECES: [&str; 3] = [" of req)", "req.on('data'", "request.on('data'"];
/// How far below the first piece it takes a script says when it stops.
const NEAR: usize = 4;

pub(super) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    super::host_scripts::texts(root, files).flat_map(|(file, text)| refused(&file, &text)).collect()
}

/// Each line of a host's script that lets a body into memory uncounted.
fn refused(file: &str, text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate().filter(|(_, line)| super::host_scripts::is_code(line)) {
        let mut refuse = |why: &str| found.push(format!("{file}:{}: {why} (decision 0233)", at + 1));
        if line.contains("delete req.headers['x-weft-function']")
            && !text.contains("holdBody(name, req, res,")
        {
            refuse("calls a function with a request whose body nobody counts: `holdBody` first");
        }
        if WHOLE.iter().any(|read| line.contains(read)) {
            refuse("reads a whole body, however large: take it piece by piece, up to a limit");
        }
        let near = || lines.iter().skip(at + 1).take(NEAR).any(|line| line.contains("> most"));
        if PIECES.iter().any(|read| line.contains(read)) && !near() {
            refuse("takes a body in pieces and never says when it stops: `if (size > most)`");
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_function_called_with_a_body_nobody_counts() {
        let was = "async function answer(req, res) {
  const name = req.headers['x-weft-function'];
  delete req.headers['x-weft-function'];
  const ends = holdToLimit(name, res);
  try {
    const found = await load(name);
    await found.node(req, res);";
        let found = refused("bins/agent/src/functions.mjs", was);
        assert!(found.len() == 1 && found[0].starts_with("bins/agent/src/functions.mjs:3: "), "{found:?}");
        let fine =
            was.replace("  try {", "  const body = holdBody(name, req, res, bodies[name], ends);\n  try {");
        assert_eq!(refused("a.mjs", &fine), Vec::<String>::new());
    }

    #[test]
    fn refuses_a_body_read_with_no_limit() {
        for was in [
            "    for await (const chunk of req) chunks.push(chunk);",
            "    for await (const chunk of req) {\n      chunks.push(chunk);\n    }",
            "  req.on('data', (chunk) => chunks.push(chunk));",
            "  const body = await request.arrayBuffer();",
            "  const { name } = await request.json();",
        ] {
            assert_eq!(refused("a.mjs", was).len(), 1, "{was}");
        }
        for fine in [
            "    for await (const chunk of req) {\n      size += chunk.length;\n      if (size > most) throw tooLarge();",
            "// a function reads its body whole more often than not (`request.json()`)",
            " * `await request.text()`, say",
            "      for (const name of ['arrayBuffer', 'blob', 'json', 'text']) {",
            "    pipeline(req, upstream, () => undefined);",
        ] {
            assert_eq!(refused("a.mjs", fine), Vec::<String>::new(), "{fine}");
        }
    }
}
