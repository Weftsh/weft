# 0117: Fuzz targets, run over their seeds on every affected run and under cargo-fuzz on demand

Date: 2026-12-07. Status: accepted.

## Question

The PRD's quality gates ask for fuzz targets on the router's request parsing, the config parsers and the agent
protocol, with no new crashes before a release. Everything those parsers read comes from someone Weft does not
trust: a visitor (a URL, a query, the PROXY header an edge server writes), a repository (every deploy file), the
network between an agent and the control plane, and a person uploading a folder to deploy. Which parsers are fuzzed,
what does a fuzzer check beyond "it does not crash", and where does it run, given that cargo-fuzz needs a nightly
toolchain and the workspace forbids `unsafe`?

## Decision

- **A crate of targets, `crates/fuzz` (`weft-fuzz`, layer `fuzz`)**, each a function of bytes that panics when a
  promise breaks, listed in `weft_fuzz::TARGETS`:
  - `proxy_header`: the router's reader of a PROXY v2 header never takes more than it was given, and reads back the
    visitor a header the router wrote names, whatever follows it, and "more to come" while it is cut short.
  - `url_path`: a URL path names a file under the build's root or nothing, never a file through `..` and, served
    from a checkout, never `.env`, `.git` or anything Vercel would not upload; each segment decodes exactly as RFC
    3986 says (an oracle written apart from the router's decoder), or not at all.
  - `query`: a query's parameters decode as RFC 3986 says, `+` as a space, the same way for the preview and image
    routes; a malformed escape is refused by the image route, which must not guess at a URL to fetch.
  - `route_pattern`: vercel.json's patterns (compiled to the JavaScript regular expressions Vercel uses, look-around
    included) read or are refused, match or not, and fill a destination, within libFuzzer's time per input.
  - `request_values`: preview labels, custom domains, address ranges, remote image URLs, versions and version
    ranges, image requests, cron schedules and the progress lines of a build's log (decision 0224) each read or are
    refused, and what reads once reads the same again from how it is written.
  - `config_files`: vercel.json, platform.json, a build output's config, a Procfile, a Dockerfile and package.json,
    as bytes a repository may hold (not UTF-8 among them), each read or refused with a message, and the routes a
    file gives compiled and walked as the router walks them.
  - `agent_protocol`: a claim's answer, the routing table, the upstreams and the router's load report (each as JSON,
    from the control plane or the router beside the agent), and a deploy spec, read or refused; one that reads is
    written and read back as itself, so what an agent keeps on disk means what it was sent. And the sums a release
    is checked against yield a sum or nothing.
  - `upload_archive`: whatever an uploaded folder's archive holds, unpacking it writes only into the deploy's folder
    (nothing beside it, through `..`, an absolute path, a link or a hard link) and keeps no set-id bit.
  - `name_server` (added 21 December 2026): whatever a datagram holds, what Weft's name server sends back fits one
    packet, is an answer and is never answered itself; and a query that does not ask exactly one question gets back no
    more than it sent, whoever it says it is from (decision 0050).
  - `ssh_log_lines` (added 29 December 2026): whatever sshd's lines hold, the address of a failed sign-in is the one at
    the line's end, and no user name, which whoever tries to sign in picks, makes a line name another address.

  Everything else a visitor sends is read by hyper, rustls and serde, which are fuzzed upstream.
- **Seeds in the repository, run by every affected run.** `crates/fuzz/seeds/<target>/` holds inputs that reach each
  promise (a real PROXY header, `/%2e%2e/`, a tar with `../`, a link out and a set-uid file), and the crate's test runs
  every target over every seed, so `cargo xtask affected` and CI exercise the targets whenever the code they reach
  changes, in well under a second. Whatever a fuzzer finds is kept there as a seed, named for what it found, so it
  stays fixed. A test holds the seeds, the list of targets and the shell's binaries to the same names.
- **cargo-fuzz on demand, through a shell outside the workspace.** `fuzz/` is cargo-fuzz's own package: one libFuzzer
  binary per target that calls into `weft-fuzz`. It is outside the workspace because libfuzzer-sys's entry point is
  `#[no_mangle]`, which `unsafe_code = "forbid"` refuses, and because it alone builds with nightly, which libFuzzer's
  instrumentation needs. Its lockfile is the workspace's, copied in by each run, so the code fuzzed is the code
  shipped. `cargo xtask fuzz [--time s] [target...]` runs each target for five minutes by default on the nightly
  pinned in `xtask/src/fuzz.rs`; the heavy workflow (decision 0114) runs every target side by side for twenty
  minutes each, keeping what it found as an artifact.

## Consequences

- A new parser of outside input gets a target and seeds in the same commit; the test that holds the names fails
  until the shell builds it and the heavy workflow's matrix lists it.
- The nightly is pinned as the stable toolchain is, and moved deliberately; nothing but the fuzzers builds with it.
- The first runs, a minute per target, found the router's percent-decoders lenient: `%+2` read as byte 2 (Rust's
  number parser takes a leading `+`) and `%E` at the end of a parameter as byte 14. One strict decoder now serves the
  three routes that had their own, and both inputs are seeds (`found-...`).
- The first run on GitHub's runner (heavy run 48291857752, 9 December 2026) found, 14 seconds into `upload_archive`, an
  uploaded folder whose entry gave it mode 0377: tar set it as given, and an agent that is not root (as the runner's
  user is, and an installed agent) could neither list it to remove its unpacking folder nor, later, remove the build.
  Root lists any folder, which is why it never showed here. An upload's folders are now 0755, whatever their entries
  say, and the agent removes what it made whole, opening a folder to its owner where it must (a cache's read-only
  folders, as Go's module cache has). The input is a seed (`found-a-folder-its-owner-cannot-list`); the target then
  ran five minutes as `nobody` (348,317 inputs) and found nothing. Run a finding that reads or removes files as a user,
  not root: `setpriv --reuid=65534 --regid=65534 --clear-groups` with a `TMPDIR` that user owns.
- The same run found two patterns fancy-regex reads from Oniguruma and PCRE, which JavaScript's regular expressions
  (decision 0049) do not have: in `route_pattern`, a conditional on a group that does not exist,
  `/((?(5)LQp!\x16T)*/\x16l)`, which panicked in the engine as it matched; and in `config_files`, a build output
  route whose source calls itself (`(?P>0)`), which took 19 seconds to compile here. Every pattern a deploy writes
  (a route's source, a condition's value, a preset's default routes) now goes through one guard
  (`crates/domain/src/deploy_regex.rs`) that reads it first and refuses conditionals, subroutine calls and
  recursion, backtracking verbs, `\K`, `\G` and the absent operator, saying which, as the deploy's warnings say of
  a pattern that cannot be read. Both inputs are seeds (`found-...`); the two targets then ran four minutes each here
  (284,315 and 1,347,915 inputs) and found nothing.
- With those fixed, every target ran its 20 minutes on the runner and found nothing (heavy run 48303619808, on
  `fce085c`, 9 December 2026), in millions of inputs each: `proxy_header` 150.3 million, `query` 121.2 million,
  `agent_protocol` 28.3 million, `request_values` 16.8 million, `url_path` 9.0 million, `config_files` 2.9 million,
  `upload_archive` 2.2 million and `route_pattern` 1.4 million.
- Coverage-guided fuzzing finds what a fixed seed set cannot, but only when someone starts it: like the other heavy
  suites, it runs before a release until the maintainer agrees to a schedule.
