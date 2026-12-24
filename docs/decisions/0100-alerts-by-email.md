# 0100: Alerts are mailed to the addresses a team confirms, from an outbox beside the activity log

Date: 2026-12-07. Status: accepted.

## Question

The PRD: "an offline server raises an alert while its apps keep their last state" ("App lifecycle"), and of the
servers limit, "Near the limit we alert" ("Autoscaling"). Until now the activity log was the alert (decisions 0073 and
0074): a team learned of an offline server or a production that stopped answering only by looking. Who is told, by
what, and how is it never sent twice, or to someone who did not ask?

## Decision

- **Alerts are mailed**, the first channel: every team has email, and a chat tool takes mail too. Eight things are
  alerts, each already told once in the team's activity log by the compare-and-set that decides who tells: a server
  gone offline and back (0074), the servers limit near (0073), production down and back up (0055), a takedown
  (0089), its project put back, and, since 24 December 2026, a server that goes back because a Weft release broke its
  apps (0069). "The servers limit near" is the autoscaler adding a server that leaves the account
  one short of its limit or at it, and holding at the limit; a dry run's words and a server added with room to spare
  stay in the log alone. Nothing else is mailed: a build that failed is for the person who pushed, and is shown where they look.
- **To the addresses the team names, each confirmed first.** `weft alerts add ops@example.com` (the dashboard's team
  settings, the MCP tool `add_alert_address`) mails the address a link; until someone opens it and presses Confirm,
  the address gets nothing. So Weft is never a way to mail someone who did not ask, which matters on a hosted control
  plane anyone may sign up to (0088). The link's token is random, kept only as its digest, and good for a day; the page
  it opens (`/alerts/confirm`) confirms on a press, a POST of its form, not on the GET, which mail scanners make. It
  is served with `Cache-Control: no-store` and `Referrer-Policy: no-referrer`, since its address holds the token, and
  a token that is not one is answered 404 without being shown back. Up to 10 addresses a team; `weft alerts`
  lists them, each confirmed or waiting, and `weft alerts remove` stops one at once. An address is 254 characters at
  most with nothing in it a mail header could be split on.
  Changed 21 December 2026: that one mail is counted, because the address it goes to has agreed to nothing and the
  caller only typed it. A team has it mailed at most every ten minutes and four times a day, has twenty addresses
  mailed a day in all, and an address is mailed sixteen a day whoever asks, past each team's first of the day
  (`weft_domain::ConfirmationsSent`). That first goes out whatever other teams have sent there (22 December 2026):
  held to the count they share, a few teams could have kept the address's own from ever confirming it, a day at a
  time. What is left is that every team there is may have one mail a day sent to an address; what bounds that is how
  many teams a person may make (0088). The counts are a table of their own (`alert_confirmations`), so removing the
  address forgets none, taken under a lock per team and per address, so calls side by side count each other. A mail
  the relay could not be handed is not counted; one it turned away is. The refusal says how long to wait, that the
  address was mailed lately only to a team that had it mailed, and never that another team named it.
  `mail-sent-uncounted` holds every other mail to saying what counts it.
- **From an outbox written with the entry.** The entry that tells the team and its alert are written in one
  transaction, so an alert exists exactly when the team was told in the log, once, whichever control plane told it.
  Every control plane looks for alerts to send every half minute, each claimed under a ten-minute lease with a
  skipped row lock (as background jobs are, 0057): one mail per confirmed address, each address marked mailed as soon
  as its mail is sent, so a later claim mails only those still to be mailed, then the alert is marked sent. A control
  plane sends only while its own lease has time left, and lets go of a claim whose lease runs out; the store takes a
  claim's marks only while it still holds that claim. A send that fails is tried again after 1, 2, 4 minutes and so
  on up to an hour, and given up a day after the alert was raised. An alert that ends (sent, held, given up) leaves
  the outbox; the log keeps its entry.
  Changed 21 December 2026: one team's alert that cannot be seen through, a digest its address refuses included, no
  longer ends the pass: it is said in the log and the next team's alert is mailed (`mail-failure-ends-the-pass`).
- **At most 30 alert mails a team in an hour**: past it an alert is marked held, not sent, and stays in the log.
  A server flapping between offline and back is the case it is for. Debounce, coalescing, planned-upgrade
  suppression, flap cooldown and first-deploy ACME grace (decision 0196) cut that case further before the cap.
- **Over SMTP**, which every mail provider takes (SES, Postmark, Resend, Mailgun, a company's own): `WEFT_SMTP_URL`
  (`smtps://user:password@host:465`, or `smtp://…:587`, upgraded with STARTTLS and refused without it) and
  `WEFT_ALERTS_FROM`. The password is never shown, logged or in Debug output. A control plane without them sends no
  mail: `weft alerts add` says so and alerts stay in the log, as before.
- **What a mail says**: the subject is what the log says ("Weft: srv_3 went offline"), and the text what and why,
  when, a link to where it shows on the dashboard, and how to stop these mails. Plain text only.

## Why

- A confirmed address is how every service that mails on someone's behalf avoids mailing people who did not ask.
  Members' own addresses would need GitHub's email scope and would mail everyone on a team; most teams want alerts in
  one shared inbox or a channel's address.
- An outbox makes "once" hold through crashes and several control planes: the compare-and-set that writes the entry
  already decides it is written once (`specs/tla/ServerOffline.tla`), and the claim is the background jobs' lease
  (`specs/tla/BackgroundJobs.tla`). How the claims mail the addresses is `specs/tla/AlertOutbox.tla`: an address is
  mailed twice only when a control plane crashed, or stalled past its lease, between sending to it and marking it
  mailed, once more for each time; as any mail relay, at least once. Writing the model found that a control plane
  holding a claim past its lease must let it go, and must not send once its lease has run out.
- SMTP keeps one adapter for every provider, and lettre is the Rust SMTP client most used.

## What this does not do

- No chat webhooks yet: a Slack or Discord channel takes mail at its own address. A webhook channel would need
  requests to any host, which the fetch adapter refuses for private addresses, and comes when asked for.
- No per-alert choice: an address gets every one. Volume is held by the hourly cap and by decision 0196's
  debounce, coalesce, planned-upgrade window, flap cooldown and ACME grace.
