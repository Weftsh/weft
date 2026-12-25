# 24. Your own bucket, against moto

moto stands in for S3, from a virtualenv of its own:
`python3 -m venv ~/.cache/weft-moto && ~/.cache/weft-moto/bin/pip install 'moto[server]==5.2.6'`
once, then `~/.cache/weft-moto/bin/moto_server -p 5056`. It checks no signature on a URL-signed request, which is why the
adapter's signatures were checked against botocore's instead (decision 0046). Make a bucket `hand-weft` in it with that
virtualenv's boto3 (`~/.cache/weft-moto/bin/python3`), then start a control plane with
`WEFT_STORAGE_PRIVATE_ENDPOINTS=1` (moto is on 127.0.0.1) and point `weft` at it.

`$W storage show` says no bucket is connected and that servers keep builds on their own disk. `AWS_SECRET_ACCESS_KEY=x
$W storage connect --endpoint http://127.0.0.1:5056 --region us-east-1 --bucket hand-weft --access-key-id x` says
"Connected hand-weft/weft/: writing, reading and deleting all worked" with the endpoint, region and key id, and a
listing of the bucket finds nothing: the probe was deleted. `$W storage show --json` has the place and
`access_key_id`, and no secret. `--bucket not-there` exits 3 with "404 NoSuchBucket: The specified bucket does not
exist"; `--endpoint s3.amazonaws.com` exits 3 with "is not an S3 endpoint" and an example; with
`AWS_SECRET_ACCESS_KEY` unset and nothing piped it exits 3 with "no secret access key: set AWS_SECRET_ACCESS_KEY, or
pipe it in (never on the command line)"; `echo x | $W storage connect ... --prefix apps/weft` connects
`hand-weft/apps/weft/`. `$W storage disconnect` says what is in the bucket stays there; again, it exits 5, "no
bucket is connected". Restarted without the switch, `--endpoint http://127.0.0.1:5056` and
`--endpoint http://169.254.169.254` both exit 3: "the endpoint is not at a public address". The sandbox's shell
has an `AWS_SECRET_ACCESS_KEY` of its own, so "no secret" has to be run with `env -u`.

`$W storage policy --bucket hand-weft` prints the IAM policy (put, get and delete on `hand-weft/weft/*`, listing only
under `weft/`) and what to make on R2, Spaces and B2; `--prefix ""` drops the listing's condition; a bucket name with a
quote in it exits 3. On the dashboard (the control plane serving `web/dashboard/out`, signed in through the GitHub
stand-in), the Servers page's Storage section says builds stay on each server; "Connect a bucket" opens the form, and
"The policy the key needs" shows the policy for the bucket and prefix as typed (`arn:aws:s3:::e2e-weft/dash/*`).
Connecting moto's bucket under `dash` says "Connected e2e-weft/dash/: writing, reading and deleting all worked", the
heading now says servers keep their builds there, the bucket's card shows the endpoint, region and key id and no
secret, and nothing is left under `dash/`. Disconnecting, after typing `e2e-weft`, puts the heading back. Looked at
on a desktop and a phone. Last run 3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: Your own bucket, against moto: connect, show without the secret, a bucket that is not there, a bad endpoint, no secret, a piped secret with a prefix, disconnect twice, the probe gone after each check; without `WEFT_STORAGE_PRIVATE_ENDPOINTS`, private addresses refused; the key's policy; the same from the dashboard's Servers page
- Result: Pass
