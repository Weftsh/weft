# 120. A deploy is told GitHub's ids for its repository, its author and its pull request

Decision 0142, on flow 119's stack with the control plane and agent stopped and started again on this build (`down.sh`,
`up.sh`; migration 0061 adds the column). acme/ghids is a Node server with this `vercel.json`, its `server.js`
answering `run repo=… login=… pr=… has_pr=…` from the same three variables:

```json
{ "buildCommand": "mkdir -p public && echo \"repo=$VERCEL_GIT_REPO_ID login=$VERCEL_GIT_COMMIT_AUTHOR_LOGIN pr=$VERCEL_GIT_PULL_REQUEST_ID.\" > public/build.txt",
  "ignoreCommand": "[ \"$VERCEL_GIT_COMMIT_REF\" != main ] && [ -z \"$VERCEL_GIT_PULL_REQUEST_ID\" ]" }
```

`push_ids.py` is flow 117's `push.py` with GitHub's `repository.id` and `head_commit.author.username` in its payload.

```sh
$W projects create ghids --repo acme/ghids
python3 push_ids.py acme/ghids main <sha> 117716146 Ada-L
ready ghids && r ghids.weft.localhost /         # run repo=117716146 login=Ada-L pr= has_pr=true
cat $BUILDS/<prj>/<rev>/public/build.txt          # repo=117716146 login=Ada-L pr=.
curl -X POST 'http://127.0.0.1:4701/_pulls?repo=acme/ghids&branch=feature/a&number=12'
python3 push_ids.py acme/ghids feature/a <sha> 117716146 'dependabot[bot]'     # and feature/b, with no pull request
$W deployments list ghids                       # both skipped: the team had no installation of the App to ask
$W members add octocat && python3 install.py octocat acme ghids                 # flow 23's install, as octocat
$W github repos                                 # acme/ghids  private
# a new commit on each branch, pushed and delivered again:
$W deployments list ghids                       # feature/a running; feature/b skipped by its ignoreCommand
cat .../<feature/a's rev>/public/build.txt        # repo=117716146 login=dependabot[bot] pr=12.
$W run ghids --deployment <feature/a's rev> 'echo "repo=$VERCEL_GIT_REPO_ID login=$VERCEL_GIT_COMMIT_AUTHOR_LOGIN pr=$VERCEL_GIT_PULL_REQUEST_ID"'
    # repo=117716146 login=dependabot[bot] pr=12
$W env set ghids GREETING hello                 # deploys main and feature/a again
    # main's build: repo=117716146 login=Ada-L pr=.   feature/a's: repo=117716146 login=dependabot[bot] pr=12.
$W deploy ghids && ready ghids && r ghids.weft.localhost /      # run repo=117716146 login=undefined pr= has_pr=true
python3 push_ids.py acme/ghids main <v2 sha> 117716146 'ada; touch /tmp/pwned-ghids'
ready ghids && r ghids.weft.localhost /         # login=undefined; /tmp/pwned-ghids does not exist
psql ... -c "select id, branch, github from revisions where project = '<prj>' order by created_at"
```

Last run 8 December 2026: every answer above as written. The first pushes of `feature/a` and `feature/b` were both
skipped because the e2e control plane comments only through the GitHub App, and no installation of it covered
acme/ghids: nobody could be asked, so no pull request was known, as the decision says. Once octocat installed it, the
push of `feature/a` was told pull request 12 and built, and `feature/b` was skipped. The stored column read
`{"repo":117716146,"author":"Ada-L"}` for main's push and the variable change's redeploy of it,
`{"repo":117716146,"author":"dependabot[bot]","pull_request":12}` for `feature/a`'s and its redeploy, and
`{"repo":117716146}` for the deploy by hand and for the push whose login was not in GitHub's shape.

## Last run

- Date: 2026-12-08
- Flow: A deploy is told GitHub's ids (decision 0142): acme/ghids, a Node server whose build writes and whose app answers `VERCEL_GIT_REPO_ID`, `VERCEL_GIT_COMMIT_AUTHOR_LOGIN` and `VERCEL_GIT_PULL_REQUEST_ID`, with an `ignoreCommand` that builds a branch only when a pull request is open from it; pushes carrying the repository's id and the author's login, pull request #12 open on the GitHub stand-in, found once the team's installation of Weft's GitHub App covered the repository; `weft run`, a variable change, a deploy by hand and a login not in GitHub's shape
- Result: Pass (decision 0142)
