# 4–6. Rollback, a custom domain, a signed push

```sh
$W env set shop VERSION v2 --environment production && $W deploy shop && ready shop
r shop.weft.localhost /                    # v2
$W rollback shop; sleep 6; r shop.weft.localhost /         # v1, its own variables as built
$W promote shop <v2 id>; sleep 6; r shop.weft.localhost /  # v2 again
$W domains add shop shop.example.test; sleep 6; r shop.example.test /
```

A rollback holds (decision 0040): with v2 live, stop the agent (`pkill -x weft-agent`), set
`VERSION v3`, `$W deploy shop`, then `$W rollback shop`. Start the agent again (its line in `tools/e2e/up.sh`): it
builds v3, which stays a ready deployment while production keeps v1, and `deployments list` ends "production was
rolled back: new deploys wait until you promote one". `$W promote shop <v3 id>` serves v3, and a v4 deploy then
goes live on its own. A rollback takes about four seconds to serve, starting the old revision's process (#52).

Push a commit to `acme/site`, then send GitHub's delivery signed with the webhook secret (`openssl dgst
-sha256 -hmac`): the answer names the new deployment; the same delivery again answers `"deployments":[]`; a
wrong signature is 401.

## Last run

- Date: 2026-12-03
- Flow 4: A second production deploy, rollback and promote, no rebuild; a rollback holds while a build finishes
- Result: Pass (decision 0040); rollback and promote again in containers

- Date: 2026-12-02
- Flow 5: A custom domain serves production
- Result: Pass

- Date: 2026-12-02
- Flow 6: A push GitHub signs deploys once; a redelivery deploys nothing; a forged one is refused
- Result: Pass
