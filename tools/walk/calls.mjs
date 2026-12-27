// calls.mjs <recorded> [area]...: every call in the recordings as a line of JSON, read back from the transcripts a
// person reads, so that there is one copy of each. Each has what it takes to send it again:
//
//   {"area","step","call":"http","method","url","to"?,"from"?,"as"?,"headers","body"?,"status","answered","text"?}
//   {"call":"weft"|"command","command","as"?,"in"?,"env"?,"input"?,"exit","text"?}     the command as it is typed
//   {"call":"mcp","tool","arguments","error","text"?}                                 one tool of `weft mcp`
//
// `to` is where a request goes when its host's name is not where it is served, as `curl --connect-to` takes it. What a
// walk makes up stands as the kind of thing it is (`<token>`, `rev_<id>`, `<scope>`): put this run's own there.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const STARTS = /^(> [A-Z]+ http|\$ (?! )|mcp> |== |-> |# )/;
/** How a command ended: its code, or the signal that ended it and, where that was its limit, that it was (send.mjs, `run`). */
const EXIT = /^ {2}= (\S+)(?: \(its limit of [\d.]+ s ended it\))?$/;
const unindented = (lines) => lines.map((line) => line.replace(/^ {2}/, "")).join("\n").replace(/^\n+|\n+$/g, "");
const some = (object) => Object.fromEntries(Object.entries(object).filter(([, value]) => value !== undefined && value !== ""));

/** `(as ann)`, `(to 127.0.0.1:8080, from 127.0.0.9)`, `(in <folder>)`, `(PORT=1)`, `(given "x" on its input)`. */
function besides(lines) {
  const found = {};
  for (const line of lines) {
    const said = /^\((.*)\)$/.exec(line)?.[1];
    if (said === undefined) continue;
    const [, to, from] = /^to (\S+?)(?:, from (\S+))?$/.exec(said) ?? [];
    const [, input] = /^given (".*") on its input$/.exec(said) ?? [];
    const [, name, value] = /^([A-Z][A-Z0-9_]*)=(.*)$/.exec(said) ?? [];
    if (to) Object.assign(found, some({ to, from }));
    else if (input) found.input = JSON.parse(input);
    else if (name) (found.env ??= {})[name] = value;
    else if (said.startsWith("as ")) found.as = said.slice(3);
    else if (said.startsWith("in ")) found.in = said.slice(3);
  }
  return found;
}
/** `name: value` lines as an object. */
const fields = (lines) => Object.fromEntries(lines.filter((l) => /^[\w-]+: /.test(l)).map((l) => [l.slice(0, l.indexOf(":")), l.slice(l.indexOf(":") + 2)]));

function request(lines) {
  const [, method, url] = /^> ([A-Z]+) (\S+)/.exec(lines[0]);
  const answered = lines.findIndex((line) => /^< \d{3}$/.test(line));
  const asked = lines.slice(1, answered < 0 ? undefined : answered);
  const body = asked.indexOf(">");
  const head = (body < 0 ? asked : asked.slice(0, body)).map((line) => line.replace(/^> {3}/, ""));
  const back = answered < 0 ? [] : lines.slice(answered + 1);
  const heads = back.filter((line) => line.startsWith("<   ")).map((line) => line.slice(4));
  return some({
    call: "http", method, url, ...besides(head), headers: fields(head),
    body: body < 0 ? undefined : asked.slice(body + 1).map((line) => line.replace(/^> ?/, "")).join("\n"),
    status: answered < 0 ? undefined : Number(lines[answered].slice(2)),
    answered: fields(heads), text: unindented(back.filter((line) => !line.startsWith("<   "))),
  });
}
function command(lines) {
  const typed = lines[0].slice(2);
  const beside = lines.filter((line) => line.startsWith("$   ")).map((line) => line.slice(4));
  const ended = lines.findLastIndex((line) => EXIT.test(line));
  const code = ended < 0 ? undefined : EXIT.exec(lines[ended])[1];
  return some({
    call: typed.startsWith("weft ") ? "weft" : "command", command: typed, ...besides(beside),
    exit: /^-?\d+$/.test(code ?? "") ? Number(code) : code,
    text: unindented(lines.slice(1, ended < 0 ? undefined : ended).filter((line) => !line.startsWith("$   "))),
  });
}
function tool(lines) {
  const [, name, given] = /^mcp> (\S+) (.*)$/.exec(lines[0]);
  return some({ call: "mcp", tool: name, arguments: JSON.parse(given), error: lines[1] === "mcp< an error", text: unindented(lines.slice(2)) });
}

/** Every call of one area's transcript, in the order it was made. */
export function calls(area, transcript) {
  const found = [];
  let step;
  let block;
  const end = () => {
    if (!block) return;
    const read = block[0].startsWith("> ") ? request : block[0].startsWith("$ ") ? command : tool;
    found.push({ area, step, ...read(block) });
    block = undefined;
  };
  for (const line of transcript.split("\n")) {
    if (STARTS.test(line)) {
      end();
      if (line.startsWith("== ")) step = line.slice(3);
      // What an area does before its first step stands under the area's own name.
      else if (line.startsWith("# ")) step ??= line.slice(2);
      else if (/^(>|\$|mcp>)/.test(line)) block = [line];
    } else if (block && (line === "" || /^( {2}|> ?|< |\$ {3}|mcp< )/.test(line))) block.push(line);
    else end();
  }
  end();
  return found;
}

// Started, not imported: by whatever path, so without its links, as node gives this file's own.
if (fs.existsSync(process.argv[1] ?? "") && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [recorded, ...wanted] = process.argv.slice(2);
  const areas = fs.existsSync(recorded) ? fs.readdirSync(recorded).filter((f) => f.endsWith(".txt")).map((f) => path.basename(f, ".txt")).sort() : [];
  const unknown = wanted.filter((area) => !areas.includes(area));
  if (unknown.length || !areas.length) {
    console.error(`nothing recorded of ${unknown.join(", ") || "any area"}; recorded are: ${areas.join(" ") || "none"}`);
    process.exit(2);
  }
  // A reader that has seen enough (`| head`) is no failure.
  process.stdout.on("error", () => process.exit(0));
  for (const area of areas.filter((a) => !wanted.length || wanted.includes(a))) {
    for (const call of calls(area, fs.readFileSync(`${recorded}/${area}.txt`, "utf8"))) process.stdout.write(`${JSON.stringify(call)}\n`);
  }
}
