# Specs

Two kinds of specification live here, and both are executable.

- `tla/`: formal models of the parts where two things happening at once can lose an app, a request or a
  server. Checked by TLC (`cargo xtask specs`, or `tools/check-specs.sh`) on every CI run. Each model has a
  `<Name>MC.cfg` that must hold and, where there is a naive version worth keeping, a `<Name>MC.must-fail.cfg`
  that must break, so the check keeps its teeth.
- `features/`: user promises as Cucumber features, in the user's words. Run by cucumber-rs against the fakes
  (and Playwright for the dashboard). A scenario whose surface does not exist yet is tagged `@pending`.

| Spec | What it models | Checked |
| --- | --- | --- |
| `Lifecycle.tla` | One app across two servers (`crates/domain/src/lifecycle.rs`): build, serve, idle, checkpoint and upload, freeze, a wake that may land on the other server, the local restore when a request beats the upload, the cold-start fallback, crashes, redeploys, a lapsed subscription; requests arriving in every state and the router's hold timeout | **Yes**, every CI run: every state of `LifecycleMC` (689 of them, three requests, two servers), with held requests always answered. Marking Frozen before the upload is confirmed must break |

## What `Lifecycle` claims

- `OneLiveInstance`: an app is never running on two servers, including when a wake places it elsewhere.
- `LiveOnlyAtHome`, `ServingIsLive`, `NothingLiveWhenStopped`: the router serves only what has a process
  behind it, and nothing runs for an app that is building, frozen, waking or failed.
- `FrozenHasValidSnapshot`: Frozen implies a valid snapshot exists. The naive freeze (mark Frozen when the
  checkpoint starts, upload after) breaks it, and `LifecycleMC.must-fail.cfg` keeps that version.
- `HeldOnlyWhileWaking`, `HeldRequestsAreAnswered`: a held request is served or gets a retryable error, never
  dropped.

Every state change in the model goes through `Go(event, to)`, which only takes steps in the `Transitions` set;
`crates/domain/src/lifecycle_conformance.rs` fails unless that set equals the Rust `TRANSITIONS` table. Its
assumptions are at the top of the file: the agent reports a process stopped only once it is, an upload is
confirmed only once the object is durable, and the control plane never re-places a live app.

The PRD lists the models to write: lifecycle, alias swap, auth session, agent update rollout and autoscaler.
Each row above is added in the commit that adds its spec.
