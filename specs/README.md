# Specs

Two kinds of specification live here, and both are executable.

- `tla/`: formal models of the parts where two things happening at once can lose an app, a request or a
  server. Checked by TLC (`cargo xtask specs`, or `tools/check-specs.sh`) whenever a spec changes. Each model
  has a `<Name>MC.cfg` that must hold and, for each naive version worth keeping, a `<Name>MC.must-fail.cfg`
  (or `<Name>MC.must-fail-<what>.cfg`) that must break, so the check keeps its teeth.
- `features/`: user promises as Cucumber features, in the user's words. Run by cucumber-rs against the fakes
  (and Playwright for the dashboard). A scenario whose surface does not exist yet is tagged `@pending`.
