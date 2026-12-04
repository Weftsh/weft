# 0065. Each project names its production branch

## Question

The PRD says "Merge to main → new immutable revision → alias moves atomically", and until now `main` was written
into the control plane as every project's production branch. A repository whose branch is `master`, `trunk` or
`production` could deploy only previews: `weft deploy shop` asked git for a `main` it does not have, and a push to
its own branch never went live. Vercel lets each project name its production branch. Which branch goes to
production, who says, and what happens to builds already under way when it changes?

## Decision

- Each project names its production branch. When it is made, it is the branch given (`--production-branch`, the
  API's `production_branch`); else the repository's default branch, when Weft's GitHub App is installed on it for the
  team and GitHub says; else `main`, as the PRD has it. It is changed with `weft projects update
  --production-branch`, the API and MCP's `update_project`, or the dashboard's Settings, and git's rules for a branch
  name hold for it as they do for a deploy's branch.
- A deploy is production's or a preview's from the moment it is made: the control plane decides it once, from the
  project's production branch then, and records it with the deployment and its build. Which variables the build and
  the app are given, where the app is placed, and whether the build goes live when it is ready all follow from that
  record, never from the project's setting at a later moment. So a change applies from the next deploy, as a change
  of root directory does, and a build already under way stays what it was made as: a preview build that finishes
  after its branch became production's does not go live with a preview's variables, and a production build that
  finishes after its branch stopped being production's goes live as it would have (decision 0040 and Deploys.tla, unchanged:
  never older than what production serves, and held while production is rolled back).
- Production keeps serving what it serves when the branch changes. `weft deploy <project>`, with no branch, deploys
  the production branch, and its build goes live once ready. The old production branch's next deploy is a preview.
- A token limited to previews (decision 0030) may deploy any branch but the project's production branch as it stands
  when the request arrives; changing the production branch needs production's reach, so such a token can never make
  its own branch production's.

## Consequences

- Deployments made before this decision were production's when their branch was `main`, and are read that way.
- Only someone who may change production can change the branch. The token check and the deploy read the setting a
  moment apart; a change landing between them makes the deploy what that person asked for, never what the previews
  token could ask for on its own.
- Weft does not move production to the new branch by itself: the next deploy does, so a person decides when.
- GitHub is asked for the default branch once, when the project is made, and only through the team's own
  installation. If GitHub does not answer then, the project is made with `main` and the control plane's log says
  so; a project is never held up by GitHub. A default branch GitHub changes later does not move the project's.
