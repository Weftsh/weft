# 3. A protected preview

Push a `feature/login` branch to `$WEFT_E2E/git/acme/shop.git`, then:

```sh
$W env set shop GREETING "hello preview" --environment preview
$W deploy shop --branch feature/login && ready shop
r feature-login--shop.preview.weft.localhost / -i         # 401: no sign-in
B=$($W bypass create shop --json | jq -r .token); sleep 6  # a token reaches the router with its next refresh
r feature-login--shop.preview.weft.localhost / -H "x-weft-protection-bypass: $B"   # the preview, its own variable
$W access allow shop share-links && $W share shop --branch feature/login --days 1  # follow the link: 303, cookie, preview
```

The first run found two bugs, both fixed with a test: the bypass cookie was always `Secure`, so a router
serving plain HTTP never got it back, and a one-day share link said "for 0 days".

## Last run

- Date: 2026-12-02
- Flow: A protected preview: refused without sign-in, opened by a bypass token (header and cookie) and a share link
- Result: Pass, after two fixes
