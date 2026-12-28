# 17. Two teams on one control plane

With `WEFT_OPEN_SIGN_UP=1` somebody new who signs in gets a team of their own (`docs/e2e/stack.md`), under an id made for it.
This flow counts on `team_other`, so give that one a member and a personal token in Postgres: a token `wbt_<64 hex>` kept in
`$E/other-token`, and rows in `members` (`team_other`, `octocat`, `added_at`) and `api_tokens` (an id, `team_other`,
`octocat`, the token's `sha256:` digest, `created_at`), both times in milliseconds. With that token, `projects
list` is empty; `projects get shop`, `deploy shop` and `env list shop` are 5 (no project called shop);
`projects create shop` is 6, "shop is taken: a project's name is its address on the platform"; `projects
create blog --repo acme/site` works, and the operator's list still shows only its own. The operator's agent
token `ci` is not in the other team's `tokens list`, and its `tokens revoke` of it changes nothing (the token
still works); `members list` shows only `octocat`, and `members remove hubot` (the operator's member) says
hubot was not a member. A signed push to `Acme/Site` deploys both `site` and the other team's `blog`; `blog`'s
build waits, because the team has no server of its own and an app is placed only on its own team's.

Then its servers. With the other token, `servers list` is empty; `servers install-script`, `servers install` of
the operator's connection and `servers label srv_a preview` are 5. `servers connect 127.0.0.1 --user deploy
--port 2222` connects one, which the operator's `servers list` does not show; its install script's key is
`wsa1.team_other.<id>.<signature>`. Start an agent with that key as `<id>` and a router on :8081: within a second
both of `blog`'s waiting builds are claimed and built there, `blog` answers on :8081 and is 404 on :8080, and
`site` is 404 on :8081. An agent started with that key as `srv_a` logs "this agent's key is <id>'s: it cannot act
as srv_a"; a deploy of `site` is still built by `srv_a` alone.

Then clouds and the activity log, after migration 0024 (every entry before it is the first team's, octocat's
`servers.connect` among them). The other team's `activity` is empty until it sets a variable on `blog`, and
then shows that alone; the operator's shows its own `env set` on `site` and not octocat's. The other team's
`clouds list` is empty and `servers create hetzner` is 5, "hetzner is not connected".

## Last run

- Date: 2026-12-02
- Flow: Two teams on one control plane: each sees and changes only its own projects, tokens, members, servers, cloud accounts and activity log, and its apps go only to its own servers; a name one has is taken for the other; a push deploys both teams' projects of its repository
- Result: Pass (decision 0041)
