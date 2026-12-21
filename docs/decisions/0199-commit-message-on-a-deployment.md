# 0199: A deployment keeps its commit's message for people to read

Date: 2026-12-21. Status: accepted.

## Question

Decision 0141 gave builds and apps the commit's message as an environment variable, read on the server that fetched
the commit, and kept it out of the control plane's store. The dashboard's Deployments tab needs that message next to
each deployment's SHA so a person can tell deploys apart without opening git. Where is it kept, and how does it get
there?

## Decision

Each revision may hold the commit's whole message (`commit_message`), held as `CommitNote` holds one (trailing space
gone, NULs dropped, cut within 2048 bytes). Older revisions and folder deploys have none, and the API and dashboard
treat that as ordinary absence.

A push writes it from GitHub's `head_commit.message` when the revision is made. A deploy that is not a push (CLI,
API, a change to a variable) leaves it empty until the server that builds it reports: the agent already reads the
message from git (decision 0141) and sends it on the job's report beside the commit SHA, and the control plane keeps
it only when the revision has none, as it does for the SHA. A redeploy of a commit that already has a message on an
earlier revision of that branch keeps that message when the push did not say one.

The deployments API answers with `commit_title` (the first line) and `commit_body` (the rest, when there is one), so
the dashboard can show the title beside the SHA and open the body only when someone asks.

## Consequences

- Decision 0141 still holds for build and runtime environment variables; this decision only keeps the message on the
  revision for people and agents reading the API.
- A control plane from before this decision ignores the report's message field; an agent from before sends none, and
  the revision stays without one until a later build of the same commit reports it, or a push says it.
