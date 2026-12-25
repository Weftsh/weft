# 89. Alerts by email

`tools/e2e/up.sh` starts the SMTP stand-in (`tools/e2e/smtp.mjs`) on :4709, over TLS from the first byte with a
certificate the stack's throwaway authority signed, and gives the control plane `WEFT_SMTP_URL`, `WEFT_ALERTS_FROM` and
`WEFT_SMTP_CA` (decision 0100). Every mail it takes lands in `$WEFT_E2E/mail/<n>.eml`; a file named `refuse-next` there
has it refuse the next one (451). A confirmation mail's body holds its token: read it decoded, never print it.

```sh
$W alerts add ops@example.test          # or the Team page's Alerts tab: "Add an address", "Mail a link"
# the newest mail to it: read with Python's email module (get_payload(decode=True)), its token never printed
curl -s "$LINK" ; printf 'token=%s' "$TOKEN" | curl -s --data-binary @- $CP/alerts/confirm   # GET shows, POST confirms
kill -TERM <srv_a's agent>              # then start it again, after the "went offline" mail
touch $WEFT_E2E/mail/refuse-next        # before it calls again: the "back online" mail is refused once
$W alerts ; $W alerts remove ops@example.test ; $W activity
```

The control plane logged "alerts are mailed through localhost:4709 from alerts@weft.localhost", never the password.
From the CLI, `weft alerts add ops@example.test` mailed "Confirm Weft alerts" with a link to `/alerts/confirm`. Opening
the link answered 200 with `cache-control: no-store` and `referrer-policy: no-referrer` and confirmed nothing (`weft
alerts` still said waiting); its form's POST answered "ops@example.test gets the alerts of the Weft team team_default
from now", and a second POST of the same token 404. The agent sent SIGTERM at 03:12:37 was gone at 03:12:55; the alert
was raised at 03:13:25 and mailed at 03:13:55, "Weft: srv_a went offline", saying why, when, the team, the activity
log's link and how to stop. With `refuse-next` in place the agent started again at 03:14:15: "srv_a is back online after
2 minutes" was refused (the control plane logged it would be tried again, "transient error (451)") and mailed at
03:15:25. MCP's `list_alert_addresses` answered the address with `added_at` and `confirmed_at`. `weft alerts remove`
said "Removed…", then, again, "The team does not name… nothing changed", and `weft activity` had both removals.

The dashboard, on a stack started again on this tree, octocat signed in, at 1280 and 390 px: the Team page's tabs read
"Members, Tokens, Alerts, Activity", its line "…the tokens agents use, where alerts are mailed, and every change made".
The Alerts tab, with no address, opened its form ("Email address", "Mail a link") over "No addresses yet: alerts are only
in the activity log. Add one above, or with `weft alerts add <address>`." Naming ops@example.test answered in 114 ms
"ops@example.test will get alerts once it confirms: a link is on its way, which works for a day.", its row marked
"waiting", "nothing is mailed here until someone opens the link mailed to it and presses Confirm". The link mailed to it
(4.eml), opened in the same browser, said "Mail the alerts of the Weft team team_default to ops@example.test: …";
Confirm said it gets them from now, and the tab then read "ops@example.test, confirmed just now". Remove asked "Stop
mailing ops@example.test?" with the address to type. Nothing scrolled sideways at either width. The agent stopped at
03:24:29 was gone at 03:24:36: "Weft: srv_a went offline" reached ops@example.test at 03:26:04, saying how to stop on the
Alerts tab's link too, and, with the agent started again at 03:26:11, "srv_a is back online after 2 minutes" at
03:26:34. A control plane with no relay (the dashboard's billed one) shows no Alerts tab. Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: Alerts by email: an address named on the Team page's Alerts tab and with `weft alerts add`, mailed a link through the SMTP stand-in, confirmed only by pressing Confirm; the agent stopped and started again, each alert mailed to the confirmed address once, a refused mail tried again; MCP lists it; removed twice
- Result: Pass
