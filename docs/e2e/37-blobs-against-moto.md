# 37. Blobs, against moto

With moto in its virtualenv
(`python3 -m venv ~/.cache/weft-moto && ~/.cache/weft-moto/bin/pip install 'moto[server]==5.2.6'`),
`up.sh`'s stack started with `WEFT_STORAGE_PRIVATE_ENDPOINTS=1`, `~/.cache/weft-moto/bin/moto_server` on 127.0.0.1:5056
with a bucket `e2e-weft`, and shop's production running in its container, from a folder of its own:

```sh
$W blobs list shop                          # exit 6: "none is connected: connect one with `weft storage connect`"
echo x | $W storage connect --endpoint http://127.0.0.1:5056 --region us-east-1 --bucket e2e-weft --access-key-id x
printf 'a picture of ada' > avatar.png; head -c 3000000 /dev/urandom > export.bin
$W blobs put shop --file avatar.png --path avatars/ada.png    # "Put avatars/ada.png (16 bytes)", 18 ms in all
$W blobs put shop --file export.bin --path exports/2026.bin   # "Put exports/2026.bin (3 MiB)"
$W blobs list shop                          # PATH, SIZE, WRITTEN: both, "less than a minute ago"
$W blobs list shop --prefix avatars/ --json # the one, its size and when it was written
$W blobs list counter                       # "counter has no blobs yet. Put one with `weft blobs put counter ...`"
$W blobs get shop --path exports/2026.bin --out copy.bin   # "Got exports/2026.bin (3 MiB) into copy.bin"; cmp: the same
curl "$($W blobs url shop --path avatars/ada.png --expires 60)"   # "a picture of ada", 200, with no token
$W blobs url shop --path ../blog/secrets.txt                # exit 3: "`..` is not a part of a blob's path: ..."
$W blobs url shop --path a.txt --expires 604801             # exit 3: "a signed URL lasts from 1 second to 7 days"
$W blobs rm shop --path avatars/ada.png     # "Removed avatars/ada.png"
$W blobs get shop --path avatars/ada.png --out gone.png     # exit 5: "there is no blob at avatars/ada.png", no file left
```

boto3 listed the bucket's `weft/blobs/prj_26zyhw1gxen3rtc2/avatars/ada.png` (16) and `.../exports/2026.bin` (3000000):
the files went straight to the bucket under shop's id, and no `.weft-part` file was left beside a download. The URL
`weft blobs url` printed is moto's own address with the file's key, signed for 60 seconds. A token made with
`weft tokens create --name blobs-ci --project shop` (previews only) was refused, exit 4, "this token reaches the
previews of shop only: this changes or reads production"; one made with `--reach production` listed the blobs.

Then as the app, inside its container (`runc ... exec <shop's container> node -e ...`), with only `WEFT_API_URL`,
`WEFT_PROJECT` and `WEFT_TOKEN`: an upload signed (200) and the file put to the URL (200), fetched back by a URL it asked
for ("hello from shop"), listed under `notes/` with its 15 bytes; counter's blobs 403 "an app's key (WEFT_TOKEN) is shop's:
it may not act for another project"; production's variables 403. A preview of shop deployed from a new branch,
`feature/blobs`, was refused with its own key: 403 "blobs are production's files, and a preview runs any branch's code, so
a preview's key (WEFT_TOKEN) cannot reach them", for an upload and a listing alike.

`weft mcp` listed `upload_blob`, `blob_url`, `list_blobs` and `delete_blob`; `list_blobs` and `blob_url` answered as the
CLI does. `weft activity` listed each `blobs.upload` and `blobs.delete` of the operator's token by its route alone, none of
the app's, and no log of the stack (control plane, agent, routers, stand-ins) held a signed URL or a blob's path.
Signed in as octocat, the team's Activity tab read "the operator's token signed an upload to shop's blobs (2 times)" and
"removed a file from shop's blobs", at 1280 and 390 px wide, with nothing scrolling sideways.

moto checks no signature on a request signed in its URL, so the refusals of a URL used for another method, another file
or after it expires are proven by the S3 stand-in in `weft-adapter-s3`, which checks SigV4 as S3 does, and by
`blobs.feature`, not here. Last run 4 December 2026.

## Last run

- Date: 2026-12-04
- Flow: Blobs, against moto: refused with how to connect a bucket before one was; a 16-byte file and a 3 MB one put with `weft blobs put`, straight into the bucket at `weft/blobs/<project id>/`; listed by path and under a prefix, as JSON, and another project's none; fetched back byte for byte with `weft blobs get`; a URL from `weft blobs url` opening its file with nothing but itself; a climbing path and a URL meant to last over 7 days refused; a removed blob gone; a previews-only token refused and a production one let in; shop's app keeping a file with its own key from inside its container, and refused for another project and the variables; a preview's key refused; the MCP tools; the activity log naming the operation and route alone
- Result: Pass (decision 0058), after a fix: `get` said where it wrote by its absolute path rather than as typed
