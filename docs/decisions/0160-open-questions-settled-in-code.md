# 0160: The router is on hyper, the agent and router are two programs, and the dashboard's places are a project's tabs

Date: 2026-12-09. Status: accepted.

## Question

Three of the PRD's open questions were answered by the code without a decision saying so (the audit of 6 December):

- "Router on Pingora or hyper; agent and router as one binary or two".
- "Five places to go: Projects, a project (deployments, previews, logs), Domains, Environment variables, Settings"
  ("UI simplicity rules"), where the dashboard's header leads to Projects, Servers and Team.

## Decision

- **The router is on hyper**, through axum for what it serves itself, hyper's client for what it passes to an app, and
  rustls (tokio-rustls) for TLS, as the control plane is. The router does more than pass requests on: it serves a
  build's files and compresses them, optimises images, answers ACME's challenges, holds requests while an app wakes or
  moves, signs who opened an app, and hands its sockets to the next release (decision 0115). All of it is plain hyper
  services. The PRD's target, overhead under 10 ms at the 95th percentile, holds with room: 0.16 ms one request at a
  time and 0.71 ms sixteen at a time (decision 0118, 7 December 2026). Pingora would put a second HTTP stack beside
  the one the control plane and the router's client side already use, for no number the PRD asks for.
- **The agent and the router are two programs**, `weft-agent` and `weft-router`, in one release archive, checked
  against Weft's signature together (decision 0069), each a systemd unit of its own:
  - The router is the only one that listens on 80 and 443 (`AmbientCapabilities=CAP_NET_BIND_SERVICE` in its unit
    alone). The agent opens no port to the outside: it dials out.
  - Visitors never wait on the agent. Restarting or moving the agent to a new release stops nothing the router serves
    (`KillMode=process`, decision 0034), and a router moving to a new release hands its sockets over so no visitor is
    refused (decision 0115).
  - Each fails alone: an agent stuck on a build or a claim does not stop requests, and a router that restarts does
    not lose a build.
  - They talk through the server's data folder and the agent's local socket, as they would in one process, so
    nothing is lost by the split but one more unit to install.
- **The dashboard's places are a project's tabs.** Domains, Environment variables and Settings belong to a project, as
  on Vercel, so they are tabs of a project's page (Deployments, Variables, Domains, Logs, Metrics, Access, Settings,
  and Jobs once there is one), and previews are deployments on the Deployments tab. The header's other two places are
  for admins: Servers, whose only setting in daily use is max servers ("the Servers page exists for admins"), and
  Team (members, tokens, the activity log and the plan). A person who deploys never needs either.

## Consequences

- The open questions on the router's stack and its binaries are closed. Where MCP is served is decision 0161.
- A server runs two Weft units and keeps two programs in each release; the upgrade test (decision 0116) moves both.
