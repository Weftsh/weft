# 0089: Hosted abuse controls: a report link, reputation checks on new apps, and takedown

Date: 2026-12-06. Status: accepted.

## Question

The PRD's "Abuse controls (hosted)" opens with "Free subdomains attract phishing: reputation checks on new apps, a report
link, and takedown that removes our DNS records within minutes", and its risks table answers "Phishing on free
subdomains: platform domain blocklisted" with "Reputation checks, fast takedown, card required". Decisions 0087 and 0088
settled the card, the account age and the daily allowances. Who may report an app and how, who takes one down, what a
takedown does and how fast, and what a reputation check looks at?

## Decision

- **A report link anyone can use, on a control plane open to sign-up.** A control plane with `WEFT_OPEN_SIGN_UP=1`
  (where strangers deploy) takes reports from strangers at `/report`: a page with a form that needs no sign-in and no
  JavaScript, asking for the address, what is wrong (phishing, malware, spam or something else), what they saw (2,000
  characters at most) and, if they like, an address to answer them at. The same `POST /report` takes JSON for programs
  that report phishing in bulk. weft.sh's footer links to it as "Report abuse" (`PUBLIC_REPORT_URL`). Like the sign-in
  pages and the webhooks, it is not an operation in the contract: whoever reports holds no token. A closed control plane
  answers 404 there, since nobody it does not know deploys on it.
- **A report is about an app the control plane serves, or it is refused.** The address must be one of the control
  plane's names on its own domains (a production or preview name) or a custom domain a project has, which says which
  project it is about; any other address is refused, "That address is not served here", so a flood of reports can only
  be about real apps. Reports of one project for one reason while it is open are one report counted again, with when it
  was last made and what others said, so a thousand reports of one page are one entry for the operator.
- **Takedown is the operator's, with the control plane's own token.** `weft abuse` (`abuse.list`, MCP `list_abuse`)
  shows the open reports, newest first, with the project and team each is about, and the projects taken down.
  `weft abuse takedown <address> --reason "..."` (`abuse.takedown`) takes a project down, closing its open reports;
  `weft abuse restore <team>/<project>` (`abuse.restore`) puts it back; `weft abuse dismiss <report>` (`abuse.dismiss`) closes a
  report with nothing done. These are the operator's alone, as the agent rollout's kill switch is (decision 0069): a
  member's token is refused with exit 4. A self-hosted operator may use them too.
- **A takedown removes the names within a minute and stops the app.** The zone is worked out from where apps run
  (decision 0050) and now leaves out every project taken down, so the next pass, at most half a minute later, removes
  its names from Weft's DNS. Its routes leave every routing table, so its servers stop serving it on every host (its
  custom domains included, whose DNS is its owner's) and stop running it, and with it its crons and background jobs.
  Its deploys are refused, saying why (exit 4). Nothing is deleted: the team can still read its logs and see its
  deployments. The team sees it on the project, with the reason and when (`weft projects get`, the
  dashboard's project page), and in its activity. A takedown is a fact the zone and the routing table are derived from,
  never a record removed once: a pass that read where apps run before the takedown may publish its names one last time,
  and the next pass takes them out again (`specs/tla/Takedown.tla`).
  Changed 21 December 2026: its background jobs wait while it is down, with no attempt spent. They were still handed to
  its server, whose router has no route for it and answered 404, so each job due in the first half hour or so had used
  up its attempts and died before a mistaken takedown was restored. Restored, what came due meanwhile is delivered at
  once.
- **Reputation checks on new apps, in two parts.**
  - *Its name.* On a control plane open to sign-up, a project whose name joins a brand phishing pages copy (PayPal,
    Apple, Microsoft, Google, a bank, a wallet, a parcel carrier) with a word sign-in pages lure with (login, verify,
    secure, account, wallet, recovery) is refused as it is made, by `projects.create` and `import.vercel` alike:
    "paypal-login reads like PayPal's sign-in page, which a name here cannot: pick another." The lists are in
    `weft_domain::reputation`; a brand alone (`paypal-checkout-demo`) and a lure word alone (`login-page`) pass.
  - *Its address.* A control plane given `WEFT_WEB_RISK_KEY` asks Google's Web Risk API, the commercial successor to
    Safe Browsing's Lookup API (whose terms allow no commercial use), whether it lists each production name on the
    platform domain as phishing, malware or unwanted software: every half hour for an app live less than seven days,
    and once a day after. A name it lists is taken down at once, as if by the operator, with the listing as the reason,
    and the operator sees it with the projects taken down, said to be the check's (`weft abuse`). When each name was last checked is kept in
    memory: a control plane that starts again checks every name once, and each control plane checks on its own.
  - The check never takes down a project the operator restored: restoring says the operator looked and vouches for it,
    and only the operator takes it down again. The store makes the check's takedown a write that holds only while
    nobody restored the project; read first and written later, a restore between the two would be undone
    (`TakedownMC.must-fail-stale.cfg`).
- **A port for the check, an adapter for Google's API.** `UrlReputation` asks whether an address is listed, and why;
  `weft-adapter-webrisk` is the only crate that speaks Web Risk (`uris:search` with the operator's key, which never
  appears in a log or in Debug output), with a fake and a contract suite both pass, and a stand-in for the e2e stack
  (`tools/e2e/webrisk.mjs`). Reports and takedowns are a new port, `AbuseStore`, in memory and in Postgres (migration
  0053).

## Why

- Free subdomains are found by people who are not users: whoever was sent the link. They must be able to report it in
  one form, without an account, or the first anyone hears is the domain on a blocklist, which takes every app with it.
- A report about an address the control plane does not serve cannot lead to any action, and accepting it would let
  anyone fill the operator's list.
- Deriving the zone and the routing table from the takedown, rather than deleting the records once, is what makes
  "within minutes" hold while other control planes are part way through a pass and a deploy finishes at the same time.
- A lure name is cheap to refuse and costs a real developer one rename. Listings are where phishing is first known
  to the rest of the web; taking a listed app down at once keeps the platform domain off the lists.
- The operator's word is final in both directions: a check that undid a restore would keep taking down an app a
  person had looked at and cleared.

## Consequences

- New settings: `WEFT_WEB_RISK_KEY` (and `WEFT_WEB_RISK_API` for the stand-in). Reports are on with
  `WEFT_OPEN_SIGN_UP=1`, and the name check with it.
- Four operations, all the operator's: `abuse.list`, `abuse.takedown`, `abuse.restore`, `abuse.dismiss`.
- A project's view gains `taken_down` (when, by whom, why), shown by the CLI and the dashboard.
- A project taken down is not checked for uptime (decision 0055): with no name in DNS and no route, every check would
  find it down and tell its team so, when they were told why already. It is checked again once it is put back.
- Web Risk is billed per lookup above its free tier, to the operator's Google Cloud project: an operator with many
  apps pays for it, and can leave the key unset.

## Changed 21 December 2026

- **The operator says whose project they mean.** A name is a team's own since decision 0195, and a takedown by name alone
  took the first project that had it: an honest team's `shop` could go down for another's. A takedown and a restore take the
  address as a report gives it, a team and name (`team_acme/shop`), a project's id, or a name only one team has; a name
  two teams have is refused, naming both.
- **What later reporters say is kept.** A report counted on an open one threw its words away, so an owner who reported
  their own app first, in words that say nothing, hid every victim's. The first five
  after it are kept, whatever is sent later, and the latest five, each once. An owner who sends that many before a victim
  writes, and as many after, still hides what the victim wrote, never that they reported: the count says so.
- **A takedown and the reports outlive the project.** Deleting a project deleted both, so a team could make a taken down
  app again under its name in a minute with nothing against it. A project taken down is not deleted until the operator puts
  it back, and open reports of a deleted project stay, with the name it had, until the operator closes them.

Changed 22 December 2026: the check's takedown, and putting a project back, are written with the word that tells the
team, its entry and its alert, both or neither (`TellsOfTakedowns` in `crates/ports/src/tells.rs`,
`TakedownMC.must-fail-split.cfg`). Told in a step after, a store that failed between the two left an app down whose team
was never told why, since the next pass finds it down and says nothing. The check asks again about an app whose takedown
failed at the next pass. The operator's own takedown is still told after it: asked again, it does both again.
