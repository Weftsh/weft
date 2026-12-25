# 28. Where a server is reached

The agent says where it is reached as it calls in (decision 0050): `WEFT_PUBLIC_ADDRESS` when given, or else
the address its own machine reaches the control plane from. `$W servers list` shows an `ADDRESS` column once
any server has one: srv_a's `127.0.0.1`. A second agent, srv_b, started as `up.sh` starts srv_a but with
`WEFT_PUBLIC_ADDRESS=2001:db8::b`, is listed with `2001:db8::b`; `$W servers list --json` carries both as
`address`, and `psql -c "select id, address from servers"` has them as the API does. Given
`WEFT_PUBLIC_ADDRESS=server.example.com`, the agent stops before calling in: "WEFT_PUBLIC_ADDRESS is an IPv4 or
IPv6 address, not `server.example.com`". The migration that adds the column ran on the stack's existing Postgres.
srv_b, stopped, goes offline and is never chosen for an app (placement takes online servers only). Last run
3 December 2026.

## Last run

- Date: 2026-12-03
- Flow: Where a server is reached: srv_a says the address it reaches the control plane from, a second agent the address it is given, a name given in its place refused; both in `weft servers list`, its JSON and Postgres
- Result: Pass (decision 0050)
