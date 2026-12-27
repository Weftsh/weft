# Specs

Two kinds of specification live here, and both are executable.

- `tla/`: formal models of the parts where two things happening at once can lose an app, a request or a
  server. Checked by TLC (`cargo xtask specs`, or `tools/check-specs.sh`) whenever a spec changes. Each model
  has a `<Name>MC.cfg` that must hold and, for each naive version worth keeping, a `<Name>MC.must-fail.cfg`
  (or `<Name>MC.must-fail-<what>.cfg`) that must break, so the check keeps its teeth.
  What each one models and claims is beside it, in `<Name>.md`.
- `features/`: user promises as Cucumber features, in the user's words. Run by cucumber-rs against the fakes
  (and Playwright for the dashboard). A scenario whose surface does not exist yet is tagged `@pending`.

## What is said of a model

`ls specs/tla/*.md` is the list of them. Each model has a file of its own, so that two branches that each add one never
meet in the same lines. This one lists none, and `cargo xtask check` refuses a model without its file, and a model
written here. The file of `<Name>.tla` is `specs/tla/<Name>.md`:

```md
# `<Name>.tla`

## What it models

Who acts, on what, and what can go wrong between two steps; the decision, and the code it stands for.

## What was checked

Each config that must hold, with how many states it has and what they are of, and each naive version that must break.

## What `<Name>` claims

- `AnInvariant`: what never happens, or what happens in the end, in words.

What each `must-fail` config does wrong, and how it breaks. What is taken as given, and what is not modelled.
```

How a model is made, and when, is step 2 of `docs/working/flow.md`.
