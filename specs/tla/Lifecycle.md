# `Lifecycle.tla`

## What it models

One app across two servers (`crates/domain/src/lifecycle.rs`): build, serve, idle, checkpoint and upload, freeze, a wake
that may land on the other server, the local restore when a request beats the upload, the cold-start fallback, crashes,
redeploys, a lapsed subscription; requests arriving in every state and the router's hold timeout

## What was checked

**Yes**, every CI run: every state of `LifecycleMC` (689 of them, three requests, two servers), with held requests
always answered. Marking Frozen before the upload is confirmed must break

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
