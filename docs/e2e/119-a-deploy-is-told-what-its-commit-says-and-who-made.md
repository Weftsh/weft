# 119. A deploy is told what its commit says and who made it

Decision 0141, on flow 118's stack with only its agent stopped and started again on this build. acme/venv's
`vercel.json` is given an `ignoreCommand` that logs the first line of what the commit says and skips the deploy when it
holds `[skip deploy]`, as Vercel's community answer has it, and a build command that also writes
`public/commit.txt` from `VERCEL_GIT_COMMIT_MESSAGE` and `VERCEL_GIT_COMMIT_AUTHOR_NAME`:

```json
"ignoreCommand": "echo \"asks=$(echo \"$VERCEL_GIT_COMMIT_MESSAGE\" | head -1)\"; echo \"$VERCEL_GIT_COMMIT_MESSAGE\" | grep -qF \"[skip deploy]\""
```

```sh
git -c user.name="Ada Lovelace" commit -m "Fix a typo [skip deploy]" && git push <venv.git> HEAD:main
python3 push.py acme/venv main <sha>            # GitHub's signed push, as flow 117 delivers it
$W deployments list venv                         # the newest: skipped: ... exited 0: vercel.json's ignoreCommand skips this deploy
$W logs venv | grep asks=                        # asks=Fix a typo [skip deploy]
git -c user.name="Zoë Ångström" commit -m "Show the commit's note" -m "It has a body line." && git push ... && python3 push.py ...
ready venv && r venv.weft.localhost /commit.txt
    # message=Show the commit's note
    #
    # It has a body line.
    # by=Zoë Ångström
```

acme/vnextapi's `app/env/page.js` (rendered on request) adds `author=` and the first line of the message, and
`app/prefixed/shown.js`, flow 118's client component, adds `NEXT_PUBLIC_VERCEL_GIT_COMMIT_AUTHOR_NAME`:

```sh
git -c user.name="Ada Lovelace" commit -m "Show who made the commit" -m "Body: on the env page." && git push ...
$W deploy vnextapi && ready vnextapi
r vnextapi.weft.localhost /env | grep -o '<pre>[^<]*</pre>'
    # ... GREETING=unset author=Ada Lovelace message=Show who made the commit
r vnextapi.weft.localhost /prefixed | grep -o '<p>.*</p>'    # with React's <!-- --> markers taken out:
    # <p>ran=server url=main--vnextapi.preview.weft.localhost env=mine production=mine.example ref=main author=Ada Lovelace</p>
r vnextapi.weft.localhost /_next/static/chunks/app/prefixed/page-<hash>.js | grep -o '"Ada Lovelace"'   # inlined
$W run vnextapi 'echo "by=$VERCEL_GIT_COMMIT_AUTHOR_NAME says=$(echo "$VERCEL_GIT_COMMIT_MESSAGE" | tail -1)"'
    # by=Ada Lovelace says=Body: on the env page.
```

Last run 8 December 2026: every answer above as written. The skipped push's `ignoreCommand` was the only step that ran
for it; the next push's own `ignoreCommand` logged `asks=Show the commit's note` and let it build. The message kept its
blank line and body, and the author's accents came through whole, at build time, in the running app and in `weft run`.

## Last run

- Date: 2026-12-08
- Flow: A deploy is told what its commit says and who made it (decision 0141): acme/venv's `ignoreCommand` reading `VERCEL_GIT_COMMIT_MESSAGE`, a push saying "Fix a typo [skip deploy]" skipped and the next one, with a body line and an author named "Zoë Ångström", built with its whole message and author written by its build; acme/vnextapi (Next.js 15.5.4) showing the author and first line on a page rendered on request, its client component the author under `NEXT_PUBLIC_`, inlined in the browser chunk; `weft run` seeing both
- Result: Pass (decision 0141)
