# 86. A project's own build settings

The e2e stack (`WEFT_E2E_HTTPS=1 tools/e2e/up.sh`), restarted on this tree's binaries (Postgres kept, so migration
0058 ran on start). `acme/plain` is a bare repository in `$E/git` holding only `README.md`; `acme/site` has the
vercel.json `{"cleanUrls": true, "outputDirectory": "public", ...}`.

```sh
$W projects create plain --repo acme/plain
$W projects update plain --build-command "mkdir -p out && echo '<h1>Mine</h1>' > out/index.html" --output-directory out
$W deploy plain && ready plain && r plain.weft.localhost /
$W projects update plain --build-command "mkdir -p out && echo '<h1>Changed</h1>' > out/index.html"
$W deploy plain && ready plain && r plain.weft.localhost /
$W projects create site2 --repo acme/site
$W projects update site2 --build-command "echo built by the project command" --output-directory nowhere
$W deploy site2 && ready site2 && r site2.weft.localhost /about && $W deployments logs site2 <id>
cd <a clone of acme/plain> && $W dev plain               # refused
$W projects update plain --dev-command 'python3 -m http.server $PORT' && $W dev plain   # refused until --accept-command
$W dev plain --accept-command   # then curl it (decision 0033, changed 21 December 2026)
```

`projects update plain` showed `install (the repository's or its framework's)`, `build mkdir -p out && ...`, `output
out`. Its deploy ran on srv_a, read "runs: the router, serving the files in `out`", and the router answered
`<h1>Mine</h1>`; with the build command changed, the next deploy answered `<h1>Changed</h1>`. site2's deployment
served `public` (`/about` answered `<h1>about</h1>`) with the warning "vercel.json: outputDirectory: set here, so the
project's output directory `nowhere` is not used", and its build log showed `$ echo built by the project command`:
vercel.json wins setting by setting, and the project's settings fill what it leaves unset. `weft dev plain` in a
clone of `acme/plain` exited 3 with "no dev command here: ... or set the project's with `weft projects update
--dev-command`"; with the dev command set it said "plain runs at http://plain.localhost, with its 0 preview variables:
python3 -m http.server $PORT", and `curl -H "Host: plain.localhost" http://127.0.0.1/README.md` had `# plain`.

The dashboard, on the same stack (its control plane serving this tree's `web/dashboard/out`), signed in as octocat
through the GitHub stand-in: plain's Settings tab read "Builds with: Its own build command `mkdir -p out && ...`,
output directory `out`, development command `python3 -m http.server $PORT`, where `vercel.json` does not set the
same; the framework Weft finds fills the rest." Its Change button opened the four fields filled with what the project
keeps; the build command set to write `site/index.html`, the output directory to `site` and the development command
emptied, Save said "Saved: the next build of plain uses its own build command ..., output directory site." and the line
changed to match; `../up` as the output directory was refused in the API's words. `$W deploy plain` then read "runs:
the router, serving the files in `site`" and the router answered `<h1>From the dashboard</h1>`. Importing `storefront`
from the Vercel stand-in on the Projects page (into `store4`, and `store5` at 390 px) said "Carried the build settings
made on Vercel's dashboard: build command `npm run build --if-present`." under the import's notice. Both screens were
looked at at 1280 and 390 px, light and dark, with nothing scrolling sideways. Last run 6 December 2026.

## Last run

- Date: 2026-12-06
- Flow: A project's own build settings: `acme/plain`, a repository holding only a README, built by the project's build command into its output directory and served by the router; the build command changed and deployed again, served the new page; `acme/site`, whose vercel.json names `public`, built with the project's build command (which vercel.json leaves unset) and served from `public`, its deployment warning that vercel.json's outputDirectory passes over the project's `nowhere`; `weft dev` refused a README-only folder until the project had a dev command, then ran it; the dashboard's Settings tab changed them and the next deploy served what it set, and its Vercel import named the build command it carried
- Result: Pass (decision 0098)
