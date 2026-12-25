# 99. The API answers as its OpenAPI document says

A control plane started by hand (`WEFT_TOKEN=... WEFT_LISTEN=127.0.0.1:4790 target/debug/weft-control-plane`, data in
memory), and each answer checked with Python's `jsonschema` (Draft 2020-12, as OpenAPI 3.1 has it) against the
document the control plane served, not with the contracts crate's own checker:

```sh
curl -sD- http://127.0.0.1:4790/v1/openapi.json -o served.json   # no token: 200, application/json, max-age=300
cmp served.json docs/openapi.json                                # the same 271,451 bytes
python3 -c 'import json, openapi_spec_validator as v; v.validate(json.load(open("served.json")))'   # valid 3.1.0
```

Then 31 calls with the operator's token, each answer held to the schema the document gives its operation and status:
`projects.create` (201) through `get`, `update`, `env.set` (and a dry run), `env.list`, `env.unset`,
`deployments.create` as a dry run (200, the plan) and for real (202), `deployments.list`, `domains.add` and `list`,
`bypass.create` and `list`, `access.show`, `firewall.block` and `show`, `metrics.get`, `uptime.get`, `logs.get`,
`servers.connect` (201) and `list`, `tokens.create` and `list`, `auth.whoami`, `activity.list`, `members.list`,
`storage.show`, and two refusals: `projects.get` of a project that is not there (404) and `projects.create` with a name
that cannot be one (400), each an `ApiError`. All 31 fit. Two calls first sent inputs the operation does not take
(`cidr` for `range`, `name` and `address` for `host`) and were refused with 400 and an `ApiError` that fits; with the
inputs the document names, both succeeded. Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: The API answers as its OpenAPI document says (decision 0110): the document served at `/v1/openapi.json` the same bytes as `docs/openapi.json` and valid OpenAPI 3.1, and 31 calls' answers, two refusals among them, each fitting its operation's schema under Python's `jsonschema`
- Result: Pass
