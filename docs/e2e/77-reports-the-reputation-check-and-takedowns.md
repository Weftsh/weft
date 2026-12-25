# 77. Reports, the reputation check and takedowns

The stack open to sign-up, with the Web Risk stand-in (decision 0089): `WEFT_OPEN_SIGN_UP=1 WEFT_E2E_WEB_RISK=1
tools/e2e/up.sh`. The control plane logs "each production's address is checked with Web Risk at
http://127.0.0.1:4707". `$W projects create site --repo acme/site`, `$W deploy site`: live at site.weft.localhost.

Reports, with no account, at `http://127.0.0.1:4700/report`:

- `GET /report?address=https%3A%2F%2Fsite.weft.localhost%2Flogin`: 200, the form with the address filled in.
- The form posted with that address, "phishing" and what was seen: 200, "Thank you".
- JSON from a program, `https://main--site.preview.weft.localhost/`, phishing: 201 `{"taken":true}`.
- JSON for `https://example.com/`: 400 `invalid_input`, "That address is not served here: only apps on this control
  plane can be reported to it".
- The form posted with `"><script>alert(1)</script>` as the address: 400, the form again with "That is not a web
  address" as an alert, and no `<script>` in the page.
- `$W abuse`: one report waiting, "site (team_default) phishing reported 2 times", with the first address and words.

The reputation check: `POST :4707/_stand-in/listings` listed `https://site.weft.localhost/` as social engineering.
The check's next pass, 24 s later, asked about it once and logged "the reputation check took an address
down: Google's Web Risk lists it url=https://site.weft.localhost/". Then `site.weft.localhost` was NXDOMAIN at :5353;
`$W abuse` said no report was
waiting (the takedown closed it) and listed site "taken down by this control plane's reputation check: Google's Web
Risk lists https://site.weft.localhost/ for phishing"; `$W deploy site` failed with exit 4 in the same words;
`$W activity` said "reputation check: took site down"; the router answered 404 for it after the agent's next turn; and
`$W uptime site` still counted the one check made before the takedown.

`$W abuse restore site`: its name answered again within seconds and the router served it. The listing stayed. The
control plane, started again (so it forgot when it last asked), asked about site at once and left it up: "No report is
waiting, and no project is taken down". The key appeared in neither the control plane's log nor the stand-in's.

Then the dashboard: `$W members add octocat`, `$W abuse takedown site --reason "Phishing for a bank's customers"`, and
octocat signed in at the stand-in. The projects list showed site with a red dot, "Taken down · Phishing for a bank's
customers", and no link to its address (its name's is the row's only link). Its page showed no address or uptime badge
under the name, and above the tabs: "site was taken down by this control plane's operator: Phishing for a bank's
customers. It serves nothing; ask the operator if this is wrong." The deployment card below ("Ready", "Production",
main) links to no address: before the follow-up it still linked to site.weft.localhost. Nothing offers to deploy it
either: "Deploy a branch" is gone from beside the Deployments heading, since every deploy would be refused. weft.sh's footer, built with `pnpm --dir web/site build`, ends "Source on GitHub · Docs · Report
abuse", the last linking to `/report` (`PUBLIC_REPORT_URL`). Every screen was looked at at 1280 and 390 px, in light
and dark; nothing scrolled sideways. The only failed responses were the 401s of `/v1/me` and `/v1/projects` before
signing in. Last run 6 December 2026.

## Last run

- Date: 2026-12-06
- Flow: Reports, the reputation check and takedowns: reports at `/report` from the form and as JSON, refused for an address not served here or not a web address; the Web Risk stand-in's listing taking site down (its name gone from DNS, deploys refused, the router answering 404) and `weft abuse restore` bringing it back; the dashboard's taken-down row and page; weft.sh's footer linking to `/report`; at 1280 and 390 px, light and dark
- Result: Pass
