# 140. `weft login` in Chrome

Browsers hold a form's redirects to the page's `form-action` as well as the form's own request, so the CLI's sign-in
page, whose form is answered by a 303 to the CLI on `127.0.0.1`, names that one port in its policy (decision 0120).

```sh
WEFT_CONFIG_DIR=<a folder of its own> weft login --no-browser   # prints the page to open
# Chrome (Playwright): the page, the GitHub stand-in as octocat, then "Sign the CLI in"
WEFT_CONFIG_DIR=<the same folder> weft whoami
```

Run on 2026-12-09 against the stack's control plane, restarted on the fixed binary with its environment as it was.
With octocat not a member, Chrome followed the redirect to the CLI, which said octocat is not a member and how to add
them (exit 4). Added with `$W members add octocat`, the second run's Chrome landed on the CLI's "Signed in as octocat.
You can close this tab", the console held nothing the policy refused, the CLI said its token is kept for 90 days, and
`weft whoami` answered "octocat (a member of this team)". octocat was removed again, after which the kept token was
refused. Before the fix, the same page in Chrome logged "Sending form data to '.../v1/auth/cli' violates the following
Content Security Policy directive: "form-action 'self'"" and the CLI heard nothing.

Walked again on 2026-12-22, once the button goes through GitHub (decision 0013): "Sign the CLI in", then the stand-in,
whose heading is "Choose an account" when it was asked for the picker. Signed out, Chrome went to it twice, and the CLI said
"Signed in as octocat". Signed in as octocat, with monalisa typed there: "octocat asked, and GitHub says that you are
monalisa. Nothing was granted.", the CLI still waited, the browser was still octocat's, and the same page confirmed as
octocat then signed the CLI in. What the button is answered names neither GitHub's address nor the CLI's, and a script's
`fetch` of where it goes on to is an opaque redirect. A CLI that sends no challenge went through GitHub too, and
"stranger", on no team, was told so as before (exit 4).

Walked again on 2026-12-23, once the CLI's answer left every page: a page of Weft's own origin opened the sign-in window
and read its address, its text and its timings every millisecond. It read "Back to the command line" and neither the code
nor, without a challenge, the token, though the CLI's `127.0.0.1` address, reached by the 303 of
`/v1/auth/github/confirmed`, carried them. The CLI said "Signed in as octocat" both times.

## Last run

- Date: 2026-12-09
- Flow: `weft login` in Chrome (decisions 0013, 0120): the real CLI's page, followed in Chrome through the GitHub stand-in as octocat, confirmed with "Sign the CLI in"; Chrome follows the 303 to the CLI on `127.0.0.1` with nothing refused by the page's policy, the CLI keeps its token and `weft whoami` answers octocat; before the fix Chrome refused the redirect (`form-action 'self'`) and the CLI was never answered
- Result: Pass (fixed: the page's policy names the CLI's own port)
