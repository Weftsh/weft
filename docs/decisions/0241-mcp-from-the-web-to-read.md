# 0241: An AI product on the web signs in over MCP at its own page, and a client may be let in to read alone

Date: 2026-12-22. Status: accepted. Issue #213. It amends 0161, which left both open.

## Question

Decision 0161 hands an MCP client's code only to a program on the person's own machine. Claude on the web has none, and
keeps its token on its own servers. A client could also do all its person can. Which pages may a code go to, and how is a
client let in for less?

## Decision

- **Two pages, written in the code letter for letter**: `https://claude.ai/api/mcp/auth_callback` and the same at
  `claude.com` (`WEB_REDIRECTS`, `crates/domain/src/oauth_redirect.rs`). An address is matched whole. It is no setting: a
  page is added here once somebody has looked at how that product ties a code to the browser that asked for it.
- **The page that asks leads with where the code goes.** What a client calls itself is quoted after it, as its claim.
- **The person chooses what it may do**: read every project of the team; read the projects they tick, twenty at most, held
  by id; or everything they can, as before. Reading is chosen already for a site, and for a client that asked for the scope
  `read` alone. A form that says none of them lets nobody in. The choice is sealed in the code.
- **What reads is a list of its own** (`weft_contracts::read_only`): who it is, projects, deployments, build logs, logs,
  metrics, uptime. A new operation is refused until somebody adds it, and a test asks of every read in the contract that
  it is let through or left out with a reason. `logs.whole` and `metrics.full` are out: they answer with a link that works
  for whoever holds it.
- **The hold is in front of every route** (`bins/control-plane/src/readers.rs`), the same over MCP and the API.
  `tools/list` shows such a client only what it may use.
- **The team sees it**: the token list says what each client reads, the activity log who let which one in, at which site
  and for what. Revoking ends it on its next request.

## What could go wrong

| Threat | What stops it | What is left |
| --- | --- | --- |
| A page that looks like Claude's | Both addresses matched whole, at registration and each sign-in | Whoever holds those names |
| A stolen code | Worth nothing without the PKCE verifier; used once, within a minute | |
| A member sent someone else's sign-in link, whose yes would connect the sender | The page says which site asks, and to allow only what you have just started; reading first; Claude's page takes a code only in the browser that began (`state`) | The last is Claude's own guard, which Weft cannot check |
| Another client named "Claude" | Where the code goes leads; the name is a quoted claim | Who reads only the name |
| The token leaks from the site | By default it reads: no variable, secret or change. Ninety days, or until revoked or its person leaves | Logs hold what an app prints |
| A log line tells the agent what to do | Answers are said to be data, and a reader can change nothing | The agent's other tools |

## Consequences

- Claude on the web connects to `https://mcp.weft.sh/v1/mcp`, or a self-hosted control plane's own over HTTPS.
- A script that posts a client's sign-in form must now say what the client may do.
- Other products' pages wait for somebody to ask, and for the look above.

## 2026-12-29: ChatGPT, which only reads (#2125)

- **A third page**, whole: `https://chatgpt.com/connector_platform_oauth_redirect`. `/connector/oauth/{id}` needs a pattern: no.
- **It can only be let read**: OpenAI's plugin rules (from search results: their pages did not open here) bar selling a
  subscription and collecting secrets. `WEB_REDIRECTS` says it by where the code goes, never by the client's name; the page,
  the return from GitHub and the exchange hold it.
- **Every answer says who gave it** (`iss`, RFC 9207), as ChatGPT asks before it uses that one address.
