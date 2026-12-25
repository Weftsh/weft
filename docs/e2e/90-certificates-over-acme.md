# 90. Certificates over ACME

`WEFT_E2E_MEMORY_MB=4096 WEFT_E2E_HTTPS=1 WEFT_E2E_ACME=1 tools/e2e/up.sh` starts the ACME stand-in
(`tools/e2e/acme.mjs`) on :14000, over HTTPS with localhost's certificate from the stack's throwaway authority, and
starts srv_a's router with `WEFT_ACME_DIRECTORY=https://localhost:14000/directory` and `WEFT_ACME_ROOT` set to that
authority's root, which also lets it ask for names under `.localhost`. The control plane answers DNS on :5353 and is
closed to sign-up, so the routing table offers the first team's servers `*.preview.weft.localhost` (decision 0101).
The stand-in writes each order, each check and each certificate to `acme.log`; certificate files hold keys: never print
them.

```sh
rm -f $WEFT_E2E/data-a/acme-account.json; mv $WEFT_E2E/data-a/certs/* elsewhere/   # a server's first start
WEFT_E2E_MEMORY_MB=4096 WEFT_E2E_HTTPS=1 WEFT_E2E_ACME=1 tools/e2e/up.sh; cat $WEFT_E2E/acme.log
curl --noproxy '*' --cacert $WEFT_E2E/ca/ca.pem --resolve main--shop.preview.weft.localhost:8443:127.0.0.1 \
  https://main--shop.preview.weft.localhost:8443/      # and a production host, and another preview
openssl s_client -connect 127.0.0.1:8443 -servername main--shop.preview.weft.localhost </dev/null | openssl x509 -noout -ext subjectAltName
WEFT_E2E_HTTPS=1 WEFT_E2E_ACME=1 tools/e2e/router.sh   # a restart: nothing asked again
```

The first run found the router started while srv_a's agent was not listening yet ("the agent did not answer:
Connection refused"): its wildcard was refused for an hour ("the certificate authority is unavailable: the agent did not
answer") and every preview was issued a certificate of its own by HTTP-01. A router now asks for nothing until its agent
has answered its hello. Run again on a first start: the stand-in made one account, took order 2 for
`*.preview.weft.localhost`, found the value at `_acme-challenge.preview.weft.localhost` (one value there) and issued it,
then one order per production and custom-domain host, each "http-01 ... answered by the router", 12 certificates in
all and none for a preview. `main--shop`, `feature-login--shop` and `feature-x--counter` previews answered 401 (preview
sign-in) over HTTPS and `shop.weft.localhost` 200, each chain checked against the authority (`ssl_verify_result` 0);
the certificate a preview was served named `DNS:*.preview.weft.localhost`, issued by "Weft e2e authority", for 90 days.
The control plane logged the value "published" and "taken down", and TXT at the name was NXDOMAIN afterwards. A
router restart made no order (12 before, 12 after). With the account file changed to say it was made at another
directory and `plain.weft.localhost`'s certificate removed, the restarted router made account 49 at the stand-in in its
place (before this change it went on asking the directory the file named, which is where instant-acme takes a kept
account to), was issued the certificate, and the file, still 0600, now
names the stand-in's directory. Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: Certificates over ACME: the router, pointed at the ACME stand-in, proves the previews wildcard by DNS-01 through its agent and every other host by HTTP-01; previews served with the wildcard, nothing asked again after a restart; an account kept at another authority replaced
- Result: Pass, after two fixes
