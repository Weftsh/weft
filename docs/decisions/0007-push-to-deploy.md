# 0007: Pushes deploy through GitHub's webhook, signed; the GitHub App comes later

Date: 2026-12-02. Status: accepted.

## Question

The PRD connects repositories through a GitHub App. What makes a push deploy before the App exists?

## Decision

`POST /v1/webhooks/github` takes GitHub's push deliveries, whether from a repository webhook today or the
App later (both send the same payload, signed the same way). Its only credential is
`X-Hub-Signature-256`, HMAC-SHA256 of the exact body under `WEFT_GITHUB_WEBHOOK_SECRET`, checked in
constant time before the body is parsed. A push of a branch deploys it at the pushed commit for every
project of that repository; tags and deleted branches deploy nothing; a redelivery of a push whose commit
is already that branch's newest deployment (and did not fail) deploys nothing.

## Why

- Signature first: an attacker who can reach the control plane but lacks the secret can make it do
  nothing, not even parse JSON.
- The same endpoint serves the App, so nothing here is thrown away.

## What this leaves for later

- The GitHub App itself: installation, installation tokens for cloning private repositories, check runs.
- Removing a deleted branch's preview: decision 0258.
- Telling apart deliveries by `X-GitHub-Delivery` for an audit log.
