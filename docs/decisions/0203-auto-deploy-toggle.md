# 0203: A project can turn off automatic GitHub push deploys

Date: 2026-12-21. Status: accepted.

## Question

Some teams promote deliberately: changes stack on a staging branch or in a preview, and production only moves when
someone asks. How does a project stop GitHub pushes from deploying while keeping "Deploy a branch" / `weft deploy`
working?

## Decision

Each project has `auto_deploy` (boolean, default `true` for new and existing projects). When it is off, the GitHub
push webhook and pull-request comment path skip creating a deployment for every branch, including production: the
delivery still answers 2xx so GitHub does not retry, and the activity log records that the push was skipped because
auto-deploy is off.

A deploy someone asks for — dashboard "Deploy a branch", CLI `weft deploy`, API `deployments.create`, including a
specific commit SHA — does not consult `auto_deploy` and builds as before.

`branch_previews_enabled` stays as decision 0080 / migration 0080: when auto-deploy is on and branch previews are
off, only non-production pushes are skipped. Auto-deploy is the coarser switch.

Pending-commit / "ahead of production" surfacing via the GitHub App is not part of this decision: the App port has
no compare API today, and a graceful empty state would need a new port method.

## Consequences

- Settings, CLI (`--auto-deploy on|off`), and `projects.update` / `ProjectView` expose the flag with the same
  `on`/`off` shape as branch previews.
- The dashboard shows an "Auto-deploy off" badge on the project header and a "Manual deploys" badge on the
  Deployments tab when the flag is off, beside the existing Deploy action.
- A project's deploy paths are looked at after this switch: decision 2516 has the order, and what a push is compared with.
