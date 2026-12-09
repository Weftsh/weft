# 0167: A private network between a team's apps

Date: 2026-12-09. Status: proposed; waiting on the maintainer's answers below before any of it is built.

## Question

The maintainer asked, on 9 December 2026, whether Weft has what Vercel's rivals call a private network: of ten apps on
a server, a backend that only its frontend may reach, and nothing else able to talk to either. Vercel has nothing of
the kind between projects; Render (private services), Railway (`<service>.railway.internal`) and Fly.io (`.internal`
names on its WireGuard network) do. What does Weft offer, and how would it work across a team's servers?

## What holds today

- **No app reaches another around the router** (decision 0166): every app process, build and one-off command runs in a
  network of its own, and nothing on the server's loopback is in its reach: not another app's port, not the router,
  not the agent. So "nothing else on the server can talk to either app" already holds, except through the front door.
- **The front door is the router**, and every project has one: its production and previews have public names. A
  backend's production can be kept to the people and programs it lets in (protect production, decision 0019's access
  policy): its frontend then calls it over HTTPS with a bypass token in a variable (decision 0009), and anyone without
  one is refused. That is today's answer, and it works on one server or across several, but the backend still has a
  public address, its frontend holds a secret, and every call leaves the server and comes back.

## Proposal

- **A project can be private**: it has no public address. Its names are not published in DNS, the router answers
  "No app is deployed" to any visitor who asks for them, and it can have no custom domain. Its previews are private too.
- **A private project names the projects of its team that may reach it** (`weft network allow backend --from
  frontend`); none may until it says so. A project that is not private keeps its public address and may name callers
  as well, so that they reach it without leaving the server.
- **An allowed caller reaches it at `http://<project>.internal`**, plain HTTP inside the team's servers, with no
  secret in the caller's code: the name is in its container's `/etc/hosts`, and the caller's network (decision 0166)
  has one more forward out, to a port the router listens on for that caller alone on the server's loopback. The router
  knows who is calling by the port the call arrived on, which no other app can reach, checks that the target allows
  it, and serves the request as it serves any other: the target's replicas, woken if it is frozen, in its access log
  with the caller named. A caller also gets `WEFT_INTERNAL_URL_<PROJECT>` with the same address.
- **Production reaches production; a preview reaches the target's preview of the same branch where there is one, and
  its production otherwise.** A preview runs a branch's code, so a target may also say that previews do not reach its
  production at all.
- **Across servers, on the team's mesh.** The PRD's Phase 4 joins a team's servers in an encrypted WireGuard mesh so
  that every router can forward to a replica on any of them ("Cross-server routing"). A call for a target on another
  server goes from the caller's router to the target's router over that mesh, named with the caller, and the target's
  router believes the name only from the mesh. The mesh is held to routers: an app's outgoing connections leave as
  the server's own (decision 0166), so the server's firewall keeps every process but the router off the mesh's
  addresses, or the routers sign each call with a key apps never see. Until the mesh exists, a private project's
  callers are placed on its server, or a call across servers goes over the public routers' HTTPS with a signed caller
  header (the question below).

## Questions for the maintainer

1. **When:** before 0.1.0 (the hosted beta), or with Phase 4 (GA) and the mesh it builds anyway?
2. **Across servers before the mesh:** keep a private project and its callers on one server (placement and moves
   follow it), or carry calls between servers over the routers' public HTTPS, signed with a key the team's routers
   share? The first is simplest and holds nothing new; the second needs every router to have a certificate for a name
   a private project does not publish.
3. **Previews:** may a preview reach a target's production when the target has no preview of its branch, or only when
   the target says so?

## What it would build, in order

A TLA+ model of a caller removed while its calls are in flight (no router serves a call the target no longer allows
once it holds the table that says so); the domain's rules (private, callers, which deployment a call reaches); the
project store and its migration; the operations (`network.get`, `network.set`, `network.allow`, `network.deny`) in
the contract, with the CLI, MCP and the dashboard's Network section; the routing table's callers and ports; the
agent's forward and hosts entry; the router's per-caller listeners and the check; scenarios in
`specs/features/private_network.feature`, and a security test for each attack: a visitor asking for a private name, an
app that is not a caller asking for it, a caller asking for a target that dropped it, and a forged caller header from
the internet.
