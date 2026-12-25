# 158. The Servers page says a bucket stopped answering

The same outage as flow 157, read in the dashboard (decision 0169). On `up.sh`'s stack with the dashboard built from
this tree, moto on 127.0.0.1:5056 and its bucket `e2e-weft` connected:

```sh
kill <moto's pid>; weft deploy site   # the server finds the bucket gone
# open http://127.0.0.1:4700/servers/ as octocat, at 1280 and at 390 px
# moto again, the bucket made again: reload once `weft storage show` no longer says Degraded
```

Read the notice above the bucket: how many servers, each with since when (its title the clock time) and why, as `weft
storage show` says them; nothing scrolls sideways on a phone. Once the bucket answers, the notice is gone. With "Add a
server" and "Use another bucket" both open, and then "Servers Weft makes in your cloud", every button and field has a
name of its own.

Last run 10 December 2026: see below.

## Last run

- Date: 2026-12-10
- Flow: The Servers page says a bucket stopped answering (decision 0169): on `up.sh`'s stack on this build, with moto as the team's bucket (`e2e-weft`) and the dashboard built from this tree, moto stopped (14:10:57) and site deployed: `weft storage show` read Degraded 4 s later, and the Servers page, signed in as octocat, showed above the bucket "Degraded: the bucket stopped answering one of the team's servers. Builds made there wait on its disk and are sent once it answers." and "srv_a 20 seconds ago: the store could not write, read, delete or list: io: Connection refused (os error 111)", its time titled with the clock time, at 1280 and 390 px, nothing scrolling sideways. moto back with the bucket made again (14:11:34): `weft storage show` cleared at 14:12:18, and the page then showed no notice. With the forms that add a server and a bucket open together, the browser features had found two buttons named "Connect" and, with a cloud account's form, two fields named "Region"; after a fix the page shows "Connect the account", "Connect the bucket", "Region" and "Bucket region"
- Result: Pass, after a fix
