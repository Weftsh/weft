# 141. MCP from the control plane, signed in in the browser

An MCP client connects to `/v1/mcp` by its address and signs in with OAuth to a callback on the person's own machine
(decision 0161). The client's part is done here as MCP's authorization spec has a client do it, and the person's in
Chrome.

```sh
curl -X POST $CP/v1/mcp -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}'   # 401, WWW-Authenticate names the metadata
curl $CP/.well-known/oauth-protected-resource/v1/mcp; curl $CP/.well-known/oauth-authorization-server
curl -X POST $CP/oauth/register -d '{"client_name":"...","redirect_uris":["http://127.0.0.1/callback"]}'
# a listener on 127.0.0.1:<port>; Chrome (Playwright) opens /oauth/authorize?... with an S256 challenge and a state,
# signs in through the GitHub stand-in as octocat, and presses Allow
curl -X POST $CP/oauth/token -d 'grant_type=authorization_code&code=...&code_verifier=...&...'
curl -X POST $CP/v1/mcp -H "Authorization: Bearer <token>" -d '<initialize, tools/list, tools/call whoami>'
claude mcp add --transport http weft $CP/v1/mcp && claude mcp get weft    # in a config folder of its own
```

Run on 2026-12-09 against the stack's control plane, restarted on this build with its environment as it was, octocat
added with `$W members add octocat`. The 401 named `/.well-known/oauth-protected-resource/v1/mcp`, whose resource
was `http://127.0.0.1:4700/v1/mcp`, signed in at the control plane; the server's metadata named the three endpoints
and `S256`. Registration answered 201 with a `wmc1.` client id. Chrome's first stop was the GitHub stand-in; after it,
the consent page said "A program on your computer, calling itself Hand-run client, asks to act as octocat on this Weft
control plane ... Your browser will hand it over at 127.0.0.1:36361", with no sideways scroll at 390 px and nothing in
the console refused by its policy. Allow sent Chrome to the listener's `/callback` with `code` and `state`, the state
as sent. The exchange answered 200, a Bearer token for 7775999 s, `Cache-Control: no-store`, and the same code a
second time 400 `invalid_grant`. With the token, `initialize` (asking 2025-11-25) answered 2025-11-25, the
initialized notification 202, `tools/list` 91 tools, `whoami` `{"login": "octocat", ...}`, `list_projects` the
team's seven projects, and the same `initialize` with `Origin: https://evil.example` 403. Claude Code, given the
address with no token, listed it as "! Needs authentication"; it refuses to read a server's JSON from stdin inside a
Claude Code session, so the token was not handed to it, and never went on a command line. With octocat removed, a
`ping` with the token answered 401. The control plane's log held nothing of the code or the token.

Run again on 2026-12-23, once full access went through GitHub. Chrome, signed out, signed in as octocat and pressed "Allow"
with "Do everything you can": the stand-in asked which account it was, and the listener had heard nothing yet. As octocat,
the listener got the code with its own state; it was exchanged once (`scope` `team`), and `whoami` and `create_project`
worked. As "monalisa", Chrome stayed on "Not confirmed: octocat asked, and GitHub says that you are monalisa" and the
listener heard nothing. "Read every project" went from the button straight to the listener (`scope` `read`, and
`create_project` refused), and "Deny" with everything chosen gave `access_denied` at once. A client at claude.ai's address,
let do everything, was sent its code there after GitHub (Chrome had no internet, so the address was read and not opened).
The page and the refusal scroll sideways at neither 1280 nor 375 px, and the logs held no code and no token.

## Last run

- Date: 2026-12-09
- Flow: MCP from the control plane (decision 0161): a client following MCP's authorization spec finds where to sign in from `/v1/mcp`'s 401, reads both metadata documents, registers (its non-loopback redirect dropped), and opens the authorization in Chrome, which signs in through the GitHub stand-in as octocat and shows the consent page (desktop and phone, nothing refused by its policy); Allow sends Chrome to the client's listener on `127.0.0.1` with the code and its state unchanged; the exchange gives a 90-day bearer token (`no-store`), the same code again `invalid_grant`; `initialize` answers 2025-11-25, 91 tools, `whoami` octocat, another site's Origin 403; Claude Code itself reads the 401 as "Needs authentication"; octocat removed, the token is refused
- Result: Pass
