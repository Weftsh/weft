# 83. Deploy from a folder

A control plane on :4790 with data in memory, one real agent with its router (srv_hand1, router on 127.0.0.31:8093)
under `umask 022`, running builds and apps in runc, and the real CLI. The folder is `site/`: a Procfile (`web: python3
server.py`), a `server.py` that answers `/` with its `message.txt` and `/ls` with the names in its folder, `message.txt`
("hello from my laptop"), `public/index.html`, a `.env` and `node_modules/x/index.js`. It is not a git checkout.

```sh
cd site
$W deploy shop --folder . --dry-run          # packs, sends nothing, says what it would deploy
$W deploy shop --folder . --branch feature/login
$W deploy shop --folder .
curl --noproxy '*' -H 'Host: shop.weft.localhost' http://127.0.0.31:8093/  # weft-bare-host: own control plane (#1554); and /ls
$W projects create mono --repo acme/mono --root-directory apps/web && $W deploy mono --folder .
```

Without a bucket: the dry run said "Packed 4 files (557 bytes) from <the folder's whole path>. Nothing was sent." and
the plan. Each deploy said "Uploaded to the control plane." and "Deploying shop (...) as rev_...: building."; each build
logged "unpacked the folder uploaded for this deploy: 4 files" and went ready running `python3 server.py`. The router
answered shop.weft.localhost/ with "hello from my laptop" and /ls with "Procfile message.txt public server.py": no
`.env`, no `node_modules`. The preview asked for sign-in (401). Once a build had ended, the agent's fetch of its upload
answered 404 "... it went once its build ended ...; deploy the folder again". mono's build logged "the folder holds no
apps/web, so it is taken as the project's root directory, apps/web" and mono.weft.localhost/ answered too. Before the
agent ran, a claim made by hand showed the build's work with `commit: null` and `upload: {url:
/v1/agent/uploads/upl_..., bytes, sha256}`; that URL gave the archive to the agent's token and 401 to the operator's.

With a bucket: the control plane restarted with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`, moto on 127.0.0.1:5057 with a
bucket `up-weft`, connected with `weft storage connect` (moto's stand-in key `x`).

```sh
$W --json uploads create shop --bytes <n> --sha256 <sum>   # place bucket, method PUT, a signed URL
curl -X PUT --data-binary @site.tgz -H 'content-type: application/gzip' '<that URL>'   # no Weft token
$W deploy shop --upload <its id>
$W deploy shop --folder . --branch feature/login
$W deploy shop --upload <an upload never sent>
# another upload of the same size and sum, sent 607 random bytes by its URL, then deployed
```

The archive sat in the bucket at `weft/uploads/<project>/<upload>.tar.gz`, 607 bytes, its exact size; the deploy went
ready and served "hello from my laptop", and afterwards the bucket held no uploads, but held the build under
`weft/images/` and the build cache under `weft/cache/`. `weft deploy --folder` said "Uploaded to the team's bucket."
and its preview went ready. The upload never sent was refused, exit 6: "has not arrived whole yet: send all of it to
the URL it was given, then deploy it". The other archive of the same size was taken (the control plane checks the
size), and its build failed on the server: "the folder's archive is not what was uploaded (its size or SHA-256
differs): deploy the folder again", with production still serving.

Again on 9 December 2026, on the stack on :4700 with the agent rebuilt after an upload's folders came to be 0755 (the
fuzzer's finding, decision 0117): `weft deploy fold224 --folder .` of a folder with `app/` and `public/` went to
production, and its app's `/modes` (each folder's mode as the running app sees it) answered `./app 755` and
`./public 755`. Then an archive made by hand whose `build/app/` entry says mode 0377 (its owner may not list it), sent
with `weft --json uploads create` and a `PUT`, and `weft deploy fold224 --upload <id>`: the build logged "unpacked the
folder uploaded for this deploy: 4 files", went to production, served "hello from a folder", and `/modes` answered
`./app 755`. No `.*.unpacking` folder was left under the agent's data. Last run 9 December 2026.

## Last run

- Date: 2026-12-09
- Flow: Deploy from a folder: a folder of four files plus a `.env` and `node_modules`, deployed with `weft deploy --folder .` to production and as a preview, without a bucket (held by the control plane, gone once built) and with a moto bucket (sent by its signed URL alone, gone once built, the build kept there); a project rooted at `apps/web` deployed from a folder that lacks it; an upload never sent refused; another archive of the same size sent to the same URL refused by the server that fetched it, production serving on; an upload whose folder entry says 0377 unpacked 0755
- Result: Pass (decisions 0096, 0117)
