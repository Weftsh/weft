# `AskedAtGitHub.tla`

## What it models

A yes given at GitHub to one request of a browser's session (`bins/control-plane/src/http/asked_at_github.rs`, `use_up`
in `codes.rs`; held by `asked_at_github_tests.rs` for the command line, `oauth_github_tests.rs` for an MCP client and
`add_member_tests.rs` for a member): signing the command line in, full access for an MCP client, adding a member. A
browser that may hold a session of somebody else than who sits there, GitHub naming whoever is signed in there or
nobody, a request coming back twice at the same moment with whatever answer the browser holds, its time running out, the
person leaving the team while at GitHub, and the control plane crashing between taking the nonce and doing what was
asked

## What was checked

**Yes**, every CI run that touches a spec: every state of `AskedAtGitHubMC` (22,888 of them: two requests, two people,
three browsers, one crash), with every request ending. Six shortcuts must break: the session alone, not comparing whom
GitHub named, looking the nonce up and keeping it in a second step, a yes that says who and not what for, not looking at
the team and the time again once the nonce is taken, and one request kept for a browser

## What `AskedAtGitHub` claims

- `OnlyWhatGitHubConfirmed`: nothing is granted unless GitHub named the very person who asked, after they asked.
  `must-fail-session` asks GitHub nothing, and `must-fail-anyone` does not compare the person: whoever sits at a browser
  left signed in confirms with a GitHub account of their own.
- `GrantedAsAsked`: what is granted is the request GitHub was asked about, of its kind and for its team. In
  `must-fail-who` the yes says who, and not what for, and grants whatever comes with it.
- `OneYesGrantsOnce`: one yes grants once, though the browser comes back twice at the same moment. `must-fail-looking`
  looks the nonce up and keeps it in a second step.
- `GrantedWhileItStands`: nothing is granted after its time ran out, or for a team the person is no longer on. Comparing
  both before the nonce is taken is not enough (`must-fail-early`): they are looked at again where the thing is granted.
- `NamedInTimeGetsIt`: whom GitHub names in time, still on the team, on a control plane that stays up, gets what they
  asked. `must-fail-one` has the browser keep one request, as the one sign-in cookie does: a second one asked in another
  tab takes the first one's place, and its yes is refused. Each request is kept by itself.
- `EveryRequestEnds`: every request is granted, refused or run out.
- `AskedAgainAfterACrash`: a crash after the nonce was taken loses that request, as its nonce stays taken. The same asked
  again has a nonce of its own, and is granted.

The control plane holds that GitHub's answer is to this very request. The `state` alone does that for a browser that
brings back what GitHub sent; whoever sits at the browser can put the `state` of one request beside the code of another.
The model lets them, and has the control plane refuse it. Its other assumptions: what is sealed cannot be read or changed,
and looking at the team and the clock is one step with granting. Not modelled: GitHub taking each code once, which would
only help, and signing in itself.
