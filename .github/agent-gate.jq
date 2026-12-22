# What agent-gate makes of a pull request (decision 0225). .github/agent-gate.sh asks GitHub and puts the answers in one
# object; `judged` says what the status says. It asks nobody and runs nothing, so xtask's tests try it on a whole table
# of pull requests at once (xtask/src/agent_gate_tests.rs). How a verdict is written: REVIEW.md, "How a pull request is
# reviewed".
#
# It reads {main, base, head, author, author_writes, body, count, files: [path], said: [{at, text}], same: [commit]}:
# `said` holds the comments and reviews of those who may push here and nobody else's, `same` the earlier commits whose
# change is the pull request's own, line for line.

# What a person sees (CLAUDE.md, "From a feature to main", step 9), but for the tests beside it.
def screen: test("^web/((site|ui)/(src|public)|dashboard/(src|app))/") and (test("\\.test\\.[a-z]+$") | not);
# What waits for the maintainer: the gate itself. To have him asked about more (sign-in, billing), name it here.
def his: test("^\\.github/(agent-gate\\.(sh|jq)|workflows/agent-gate\\.yml)$");

def name: ascii_downcase | gsub("[^\\p{L}\\p{N} .'#-]"; "") | gsub("^ +| +$"; "") | gsub(" +"; " ") | .[0:40];
# A comment of HTML's is nobody's word: the pull request template is made of them.
def lines: gsub("\r"; "") | gsub("<!--[\\s\\S]*?(-->|\\z)"; "") | split("\n");
def signature: capture("^[\\s*_]*(—|–|--)\\s*(?<by>[^,]+),\\s*(?<role>[^,]+)$") // null;

# Each verdict in a text, from its first line to its signature. One in a code block or a quotation is an example.
def verdicts:
  reduce lines[] as $line ({all: []};
    if $line | test("^\\s*(```|~~~)") then .fenced |= not
    elif .fenced then .
    elif $line | test("^[\\s#*_|]*(DESIGN |TEST )?VERDICT:") then .all += [{text: $line}] | .open = true
    elif .open | not then .
    else ($line | signature) as $signed
      | if $signed then .all[-1] += $signed | .open = false else .all[-1].text += "\n" + $line end
    end)
  | .all[]
  | (.text | capture("^[\\s#*_|]*(?<kind>(DESIGN |TEST )?VERDICT):[\\s*_]*(?<word>[A-Za-z]*)")) + {
      by: (.by // "" | name),
      builder: (.role // "" | test("build"; "i")),
      commit: ([.text | match("\\b[0-9a-f]{40}\\b"; "g").string][0]),
      ran: (.text | test("(^|\\n)[\\s*_-]*end to end:[\\s*_]*[^\\s*_]"; "i")),
      looked: (.text | (contains("1280") and contains("375")) or test("(^|\\n)[\\s*_-]*no screen:"; "i")),
      asks: ([.text | match("needs human check[\\W_]*(\\w*)"; "gi").captures[0].string | ascii_downcase]
        | any(. != "none" and . != "no"))};

# Every verdict that counts, oldest first. The description says no time, so a comment's word comes after it.
def every: [(if .author_writes then .body else empty end), (.said | sort_by(.at)[].text) | verdicts];

# The earlier commits a verdict names: the script asks whether the change is still the same as it was there.
def earlier: .head as $head | [every[].commit | select(. != null and . != $head)] | unique;

def builders:
  if .author_writes | not then [.author | name] else
    [.body | lines[] | capture("^[\\s#*_-]*built by[\\s*_]*:(?<who>.*)$"; "i").who
      | splits("[,;&]| and ") | name | select(. != "")]
  end;

# Why a verdict is not the one a pull request needs, or null.
def fault($pr; $builders):
  if .by == "" then "is not signed (a last line: — name, role)"
  elif .builder or (.by | IN($builders[])) then "is by somebody who built it"
  elif .commit == null then "does not name the whole commit id"
  elif .commit | IN($pr.head, $pr.same[]) | not then "is on another commit, and the change is not the same"
  elif .kind == "TEST VERDICT" and (.ran | not) then "does not say what was run (End to end:)"
  elif .kind == "DESIGN VERDICT" and (.looked | not) then "does not say it looked at 1280px and 375px"
  else null end;

def judged:
  . as $pr | builders as $builders | every as $every
  # Each one's newest word on the change as it is. One that names no commit is about now, so that no BLOCK is lost.
  | [reduce ($every[] | select(.commit | . == null or IN($pr.head, $pr.same[]))) as $verdict
      ({}; .[$verdict.kind + "," + $verdict.by] = $verdict) | .[]] as $now
  | def lacks($kind):
      if any($now[]; .kind == $kind and fault($pr; $builders) == null) then empty else
        ([$every[] | select(.kind == $kind) | fault($pr; $builders) // empty] | last) as $why
        | if $why then "The \($kind) \($why)" else "Needs a \($kind) on \($pr.head[0:7])" end
      end;
  first(
    (select(.base != .main) | {state: "pending", note: "It does not go into \(.main), and the gate reads only what does"}),
    ($now[] | select(.word != "PASS") | (if .by == "" then "nobody named" else .by end) as $by
      | {state: "failure", note: "The \(.kind) by \($by) is \(if .word == "BLOCK" then "BLOCK" else "not PASS" end)"}),
    (select($builders == []) | {state: "pending", note: "Say who built it in the description (Built by:)"}),
    ((lacks("VERDICT"), (if any($pr.files[]; screen) then lacks("DESIGN VERDICT") else empty end), lacks("TEST VERDICT"))
      | {state: "pending", note: .}),
    ((if .author_writes | not then "its author may not push here"
      elif any($now[]; .asks) then "a verdict asks for a person"
      elif any(.files[]; his) then "it changes the gate"
      elif .count > 3000 then "GitHub lists only 3,000 of its files" else empty end)
      | {state: "pending", note: "Waits for the maintainer: \(.)", waits: true}),
    {state: "success", note: "Reviewed and run by hand, by somebody who did not write it"})
  | {state, note, waits: (.waits // false)};
