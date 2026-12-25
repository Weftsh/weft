# What is deployed

The stack is this machine's; what a deploy put live is looked at where it is served:

```sh
pnpm --dir web/site run live              # https://weft.sh and https://app.weft.sh, read only, nobody signed in
pnpm --dir web/site run live <site> [<dashboard>] --out <folder>   # the same look at a build served on this machine
```

It opens every page of the sitemap, an address with no page and the dashboard's first page, on a desktop and on a phone,
and writes a picture of each and a sheet of all of them per width. It exits 1 naming each page that answers with another
status than it should, says an error, misses something of its own, scrolls sideways, shows a button in the browser's own
look or a stretched one, runs words together, or has its header on two lines. `.github/workflows/live.yml` runs it after
every deploy and keeps the pictures 14 days (the run's `live-pictures`); look at them before calling a change to the site
or the dashboard done. Nothing of it is counted: the browser cannot reach the analytics, and a tool's API is asked as
`live-look`, which the control plane answers and does not count (decision 0211).
