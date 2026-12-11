# Weft Deploy: threat model

Date: 2026-12-10. Status: written, waiting for the maintainer's review (the PRD's GA gate: "threat model reviewed").

How to read it. Every "what stops it" names a decision in `docs/decisions/` and a code path that was opened and read
for it. Every test named was found by its exact name in the file given, and checked again by a script before this
was committed. "No test tries this" means a search found none, not that the attack works. "Unverified" means it could
not be settled by reading the repo, and says what would settle it. Keep it true: a change that closes a gap in section
5, or opens one, changes this file in the same commit.

## 1. What is worth protecting

| Asset | Where it lives | How it is kept |
| --- | --- | --- |
| `WEFT_SECRET_KEY` | The control plane's environment; `install/self-host.sh` writes it to `/etc/weft/control-plane.env` under `umask 077` | Never in the database (0006). It seals every secret below, and keys derived from it sign every server's key (`wsa1.`, 0041, `crates/domain/src/server_key.rs`), every app's key (`wak1.`, 0057, `crates/domain/src/app_key.rs`), preview grants and share links (0014, 0020). It is changed in three restarts of the control plane, or one command on a self-hosted install (0176), with what is left to end the change in section 5. |
| The operator's token (`WEFT_TOKEN`) and `WEFT_AGENT_TOKEN` | `/etc/weft/control-plane.env`; the token also in `/etc/weft/token`, root alone (`docs/self-hosting.md`) | The operator's token acts for the first team and alone runs the operator's operations (the agent rollout and halt, 0069). `WEFT_AGENT_TOKEN` may act as any server and is not held to the removed-server check (0063). |
| Sealed secrets | Postgres | XChaCha20-Poly1305, bound to what they belong to: variables (project and name, 0006), servers' SSH private keys (0070), cloud tokens (team and provider, 0041), the bucket secret (team, endpoint, bucket and key id, 0046), idempotency answers (0031), MCP authorization codes (0161). |
| Token and session digests | Postgres | Sessions, personal, agent and MCP tokens, and bypass tokens are kept as digests only (0009, 0013, 0161). |
| The operator's vendor keys | `/etc/weft/control-plane.env`; the GitHub App's key in the file `WEFT_GITHUB_APP_KEY` names | Plain on disk, root alone; kept out of `Debug` and logs (section 6). |
| A server's agent key | Only in the agent's data folder, `/var/lib/weft/server-key`, readable by the agent alone (mode 0600; `bins/agent/src/server_key.rs`). The install leaves an install key in `/etc/weft/agent.env` (`root:weft 0640`, `crates/application/src/install.rs`) and, on a server Weft made, in the first-boot script sent to the provider as `user_data` (`crates/application/src/clouds.rs`, `crates/adapters/cloud/src/{digitalocean,hetzner,vultr}.rs`): it is answered with the server's key until the agent has used that, and opens nothing after (0180) | Acts as that server: claims the jobs placed on it with their variables, reads its team's routing table, and is handed the team's bucket secret (`GET /v1/agent/storage`, 0046). |
| Keys each server makes | `<data>/identity-key` (signs `x-weft-identity` and `x-weft-caller`, 0059, 0167), the router key (proves one router to another, 0167), the server's own request key (lets its crons past the firewall, 0056) | Readable by the `weft` user alone; never shown to an app. |
| A revision's variables on a server | `<revision>.env.json` beside its build, the agent's user only (0006) | Captured when the job is claimed; redacted from logs before they leave the server (0008). |
| Frozen apps' memory | `/var/lib/weft-runtime/snapshots`, root alone (0132) | A CRIU image is a process's whole state. |
| The team's bucket | The team's own S3 | Builds, caches, blobs. Revision variables never go there (0057). The secret goes to every server of the team. |
| Customer source | GitHub | A server gets an installation token that reads one repository for an hour, handed to git in its environment (0045). |
| Weft's release key | The repository secret `WEFT_RELEASE_SIGNING_KEY`; its public half compiled into the agent (0069) | Signs `SHA256SUMS` of every release. |
| Availability | Every server | Each serves from its last routing table while the control plane is down (`docs/self-hosting.md`, "The control plane is down"). |

## 2. Trust boundaries

1. **Visitor and router**: anyone on the internet, and the router on each customer server (`bins/router`).
2. **App and app on one server**: a team's apps share a server and a kernel; a preview runs any branch's code.
3. **App and server**: an app's container and the agent, router, runtime service and files around it.
4. **Build and server**: a repository's commands and every dependency's install scripts, run by the agent.
5. **Server and control plane**: the agent dials out over HTTPS with its key; nothing dials in to it (0003).
6. **Team and team**: many customers on one control plane; no server is shared (0041).
7. **Control plane and vendors**: GitHub, DigitalOcean, Hetzner, Vultr, Vercel, S3 endpoints, Cloudflare, Route 53,
   Stripe, SMTP, Web Risk, PostHog, and the addresses teams name (0111).
8. **Person or agent and the API, CLI and MCP**: sessions, personal, agent, app and MCP tokens.
9. **Release and update channel**: GitHub releases, the install scripts, and agents moving themselves (0060, 0069).

## 3. Who might attack

- **A visitor**: sends any request to any router, and to the control plane's public routes (sign-in, OAuth,
  webhooks, `/report`).
- **A member of another team**: holds a valid session or token for their own team.
- **A removed member**: holds a session, personal token, MCP token or agent token from before; may still be in the
  GitHub organisation a policy lets in, or may have left it.
- **A malicious repository or dependency**: runs code at build time, as a build command or an install script.
- **A compromised app**: runs code at request time; production's or a preview's.
- **A compromised customer server**: holds the agent key, the server's own keys and the variables of what runs there.
- **A network attacker**: between a visitor and a router, an agent and the control plane, or the control plane and a
  vendor or server.
- **Someone with a leaked token**: a session, a personal, agent, MCP, app or bypass token, a share link, a server's
  key, `WEFT_AGENT_TOKEN`, the operator's token, a vendor key, or `WEFT_SECRET_KEY` itself.
- **A compromised release**: a binary or script that is not Weft's, from a mirror, a control plane or the release
  workflow.

## 4. Threats by boundary

### 4.1 Visitor and router

| Threat | What stops it | Test that tries it | What is left |
| --- | --- | --- | --- |
| Opening a protected preview without being let in | The router decides every request alone from a grant the control plane signed (Ed25519; routers hold the public half), bound to the host, an expiry and the browser's own verifier, then the policy against the members in its routing table (0014, 0019; `bins/router/src/preview.rs`) | `refuses_a_grant_with_another_browsers_verifier`, `refuses_a_grant_another_key_signed`, `refuses_a_grant_for_another_host_or_one_that_ran_out`, `refuses_someone_no_longer_on_the_team` (`bins/router/src/serve_session_tests.rs`); `preview-sign-in.feature`, "A sign-in link that leaks opens nothing in another browser" | A grant lasts until an hour after GitHub was read (0072). While the control plane is down, a preview opens to whoever signed in before (`control-plane-down.feature`, "Production keeps serving, and a preview opens only to someone who signed in before"). |
| Telling the app a false identity (`x-weft-identity`) | Dropped on every request on every host; the router's own is a JWT signed with the server's identity key, checked by the app with `WEFT_IDENTITY_KEY` (0059; `bins/router/src/identity.rs`) | `replaces_a_header_a_signed_in_visitor_sends_with_its_own`, `names_nobody_to_the_app_for_a_bypass_token_whatever_the_visitor_sends`, `names_nobody_to_the_app_on_a_production_that_asks_nobody` (`bins/router/src/serve_identity_tests.rs`); `preview-identity.feature`, "A header a visitor makes up never reaches the app" | An app that trusts the header without checking it is open to anything that reaches it another way. A leaked identity key forges for that server's apps alone (0059). |
| Weft's cookies reaching the app, or planted from a sibling host | The router strips both forms of its cookies (`strip_credentials` in `bins/router/src/preview.rs`); over HTTPS, Weft's cookies are `__Host-` names that no other host can set (0173) | `an_app_is_sent_weft_cookies_by_neither_name`, `over_https_a_session_is_read_only_by_the_name_no_other_host_can_set`, `over_https_share_links_and_bypass_tokens_are_kept_for_this_host_alone` (`bins/router/src/cookies_tests.rs`) | Over plain HTTP the names are unprefixed. An app's own cookies are kept apart between previews only when the previews domain is on the Public Suffix List: self-host's default `preview.<domain>` shares a site with the apps, and `sslip.io` with everyone (0173). |
| Misusing a bypass token or a share link | Bypass: a header only (a token in a URL is refused), checked by digest, for its own project, production only if made for it (0009, 0019). Share link: signed, for one project, until a day, previews only (0020) | `refuses_no_token_a_wrong_one_another_projects_or_one_in_the_url`, `keeps_a_protected_production_closed_to_a_token_for_previews` (`bins/router/src/serve_bypass_tests.rs`); `refuses_a_link_that_ran_out_is_another_projects_or_was_signed_by_anyone_else`, `never_opens_a_protected_production` (`bins/router/src/serve_share_tests.rs`) | Bypass tokens never run out (no expiry in `crates/contracts/src/bypass.rs`). One share link cannot be stopped alone (section 5). |
| Naming one's own address to pass the firewall | The address is the connection's; `X-Forwarded-For` is read only from `WEFT_TRUSTED_PROXIES` (the rightmost address not a trusted proxy) and replaced before the app sees it (0056; `bins/router/src/firewall.rs`) | `refuses_a_blocked_connection_whatever_it_says_it_is_for_and_tells_the_app_the_real_address`, `behind_a_trusted_proxy_the_visitor_is_the_rightmost_address_it_did_not_add_itself`, `a_rule_it_cannot_read_or_a_visitor_it_cannot_place_is_refused` (`bins/router/src/serve_firewall_tests.rs`); `firewall.feature`, "A visitor cannot name their own address" | — |
| Another server's app naming a visitor's address to this router | Edge servers sign each PROXY header with their router key for the receiving router; moved apps' visitors come over the pinned channel (0167; `bins/router/src/edge.rs`, `hop.rs`) | `refuses_a_header_signed_with_any_other_key_such_as_an_apps_on_the_edge_server`, `refuses_a_signed_header_whose_visitor_was_changed` (`bins/router/src/signed_pass_tests.rs`); `an_app_on_the_server_an_app_left_names_no_visitor_by_that_servers_address` (`bins/router/src/hopped_tests.rs`); `believes_a_proxy_header_only_from_the_teams_edge_servers` (`bins/router/src/edge_tests.rs`) | A server whose agent has reported no router key yet is believed by its address, as before keys (0167). |
| Flooding a server or an app | The firewall answers before sign-in, files or a wake; a per-address limit (GCRA), at most 100,000 addresses counted (0056); at most four new connections to one app at once (0166, `bins/router/src/opening.rs`) | `holds_each_address_to_its_rate_and_says_when_to_try_again` (`bins/router/src/serve_firewall_tests.rs`); the load suite's wake storm (`tools/load-test.sh`, `@load` in `targets.feature`) | Rate limits are off until a project sets one, and each router counts alone (0056). No managed rulesets. |
| Holding connections open with a slow client (slowloris) | Every connection is closed once its client stops keeping up: 10 s for its first bytes and 10 s more for its TLS handshake (`HELLO_WITHIN` in `bins/router/src/edge.rs`, `HANDSHAKE_WITHIN` in `https.rs`), 30 s for each request's head, and a connection idle between requests closed after as long (`HEAD_WITHIN` in `serving.rs`), on every listener | `closes_a_connection_that_says_nothing_once_its_moment_has_passed` (`bins/router/src/edge_tests.rs`); `closes_a_connection_whose_client_hello_never_ends`, `closes_a_connection_whose_handshake_never_ends` (`bins/router/src/https_tests.rs`); `closes_a_connection_whose_request_head_never_ends`, `closes_a_connection_idle_between_requests_once_as_long_has_passed` (`bins/router/src/serving_tests.rs`); docs/e2e.md flow 179 | No cap on connections from one address, so a client that ends a request on each of many connections every 30 s still holds them; a request's body sent slowly goes on to the app as it comes, an answer read slowly is written as it is read, and a WebSocket, once switched, has no limit. |
| Reading files outside the build, a checkout's secrets or a function's source | The router serves only the build's output and follows no link out of it | `never_serves_files_outside_the_output_directory`, `never_serves_version_control_or_secrets_from_a_checkout` (`bins/router/src/serve_tests.rs`); `refuses_a_link_out_of_the_build_to_a_file_or_a_folder` (`bins/router/src/serve_links_tests.rs`); `never_serves_a_function_s_source_or_what_only_the_platform_reads` (`bins/router/src/serve_api_tests.rs`); fuzz targets `url_path`, `query`, `request_values`, `proxy_header` | — |
| Making the router fetch a private address (image optimiser) | Remote images only from public addresses, each name resolved once, no redirects, size and time limits (0026; `crates/adapters/fetch`) | `never_reaches_a_private_address`, `follows_no_redirect_and_says_what_was_answered` (`crates/testkit/src/image_fetcher.rs`, the contract the adapter runs) | — |
| Reading a project's whole log or metrics from its router | A grant per host, signed by the control plane, good for five minutes (0085, 0099) | `opens_nothing_to_a_grant_run_out_changed_signed_by_anyone_else_or_for_another_host`, `opens_no_other_projects_log_and_nothing_for_a_project_with_none_here` (`bins/router/src/whole_log_tests.rs`) | — |

### 4.2 App and app on one server

| Threat | What stops it | Test that tries it | What is left |
| --- | --- | --- | --- |
| An app reaching another app's port, or anything else on the server's loopback, around the router | Every app process in a network of its own made by pasta: only its port forwarded in, `--no-map-gw` (0166; `crates/adapters/runc/src/network.rs`) | `an_app_reaches_neither_another_app_nor_anything_else_on_the_servers_loopback` (`crates/adapters/runc/src/network_tests.rs`, and the same name in `gvisor_tests.rs`) | Only where runc and pasta work: a server that runs plain processes gives no app a network of its own, and says so (0166, 0167). Apps an earlier agent started keep the server's network until next started (0166, "Upgrades"). |
| Reading another app's build or variables | An empty read-only root with its own build alone mounted (0047; `crates/adapters/runc/src/config.rs`) | `an_app_cannot_read_the_agents_token_or_another_apps_build` (`crates/adapters/runc/src/runtime_tests.rs`); `shows_the_app_its_own_build_and_nothing_else_of_the_agents` (`crates/adapters/runc/src/config_tests.rs`) | Every app runs as the same user (0166, "Why"; 0132: the `weft` user in a rootful container): the wall is the mount namespace, not the user. |
| One app starving the others | Memory, CPU and process limits in a cgroup, with or without root (0047, 0078) | `a_fork_bomb_stays_inside_its_app`, `an_app_that_uses_more_memory_than_it_may_is_stopped` (`crates/adapters/runc/src/runtime_tests.rs`) | pasta's ~31.5 MB a process is outside the app's limit (0166). Writes to the app's folder are measured and reported (0082); no limit on them was found in the code, so an app can fill the disk. |
| Calling a peer outside its network, a preview calling production, or a forged caller | The router knows the caller by the port the call came in on and decides by the domain's rule; `x-weft-caller` is signed by the server; a visitor's is dropped (0167; `bins/router/src/calls.rs`; `specs/tla/CallerPorts.tla`) | `refuses_a_call_to_a_project_no_network_shares_or_the_team_does_not_have`, `a_preview_with_no_twin_is_refused_unless_its_network_lets_previews_reach_production`, `replaces_a_caller_header_the_calling_app_forges_with_the_servers_own`, `drops_a_caller_header_a_visitor_sends`, `serves_no_visitor_a_private_project_by_its_name_or_its_internal_one` (`bins/router/src/calls_tests.rs`) | A call a network lets in skips the target's firewall, rate limit and preview sign-in (0167). |
| A call across servers from something that is not the team's router | TLS 1.3 with both ends pinned to router keys the routing table lists; the receiver believes the caller only if the sender runs it (0167; `bins/router/src/hop.rs`, `crossing.rs`) | `refuses_a_router_whose_key_its_table_does_not_list`, `refuses_a_program_with_no_key_of_its_own` (`bins/router/src/hop_tests.rs`); `refuses_a_call_naming_an_app_the_server_that_sent_it_does_not_run`, `a_visitor_naming_a_caller_is_still_a_visitor_and_the_app_is_never_sent_the_name` (`bins/router/src/crossing_tests.rs`) | — |
| An app using the server's own request key to pass another project's firewall | The key is written where no app can read it and counts only from a loopback connection (0056) | `the_servers_own_key_passes_from_this_server_alone_and_no_app_ever_sees_it` (`bins/router/src/serve_firewall_tests.rs`) | — |

### 4.3 App and server

| Threat | What stops it | Test that tries it | What is left |
| --- | --- | --- | --- |
| Reading the agent's key or data | Never mounted: not `/etc/weft`, the agent's data, other builds, `/etc/shadow` or SSH keys (0047) | `an_app_cannot_read_the_agents_token_or_another_apps_build` (`crates/adapters/runc/src/runtime_tests.rs`) | An escape from the container lands as `weft`, the group `agent.env` is readable by: the server's key. |
| Using kernel or process privileges | No capabilities, no new privileges, own PID, IPC, mount and cgroup namespaces, `/proc` masked (0047) | `gives_the_app_no_capabilities_no_new_privileges_and_an_unprivileged_user` (`crates/adapters/runc/src/config_tests.rs`); `an_app_sees_only_its_own_processes_and_has_no_privileges` (`runtime_tests.rs`) | The seccomp profile allows everything but io_uring (`seccomp()` in `crates/adapters/runc/src/config.rs`; 0047 "No seccomp profile yet"). Under runc the kernel is shared; gVisor is opt-in (`WEFT_RUNTIME=gvisor`, 0107) and not for Dockerfile apps. |
| A visitor reaching the app's port from outside | nftables table `inet weft` drops Weft's port range unless sent to loopback, loaded before the agent (0076); on servers Weft made, only SSH and the router's ports are open (0108) | `an_app_on_the_servers_own_network_is_closed_by_the_rules`, `an_app_in_a_container_is_reached_on_the_servers_loopback_alone` (`crates/adapters/runc/src/firewall_tests.rs`); `lets_nothing_reach_the_server_but_ssh_and_its_routers_ports` (`crates/adapters/runc/src/lockdown_tests.rs`); `closes_the_apps_ports_to_the_outside_before_the_agent_starts_any_app` (`crates/application/src/install_tests.rs`) | A server a person connected gets only the app-port rule; the rest of it is as its owner keeps it (0108). |
| Reaching a cloud's metadata service: on a server Weft made, its first-boot script and so its agent key; on a brought one, its instance's credentials | Each container's network prohibits `169.254.0.0/16` but its own `169.254.1.0/30`, and `fd00:ec2::254` and `fd20:ce::254` where the kernel has IPv6; set again on apps an earlier agent started as the next takes them over (0179; `refusing!` in `crates/adapters/runc/src/network.rs`) | `an_app_never_reaches_a_clouds_metadata_service`, `refuses_a_clouds_metadata_service_to_an_app_it_takes_over` (`crates/adapters/runc/src/network_tests.rs`, and the same names in `gvisor_tests.rs`); `refuses_a_clouds_metadata_service_again_as_the_agents_user` (`gvisor_not_root_tests.rs`); `refuses_every_link_local_address_but_the_networks_own` (`network_tests.rs`) | Only where runc and pasta work: a server that runs plain processes gives its apps no network of their own, and they reach it (0179). The agent key stays in user data for anything outside a container (section 5). |
| Climbing to root through the root runtime service or the edge-address unit | The runtime service answers the agent's user alone (`SO_PEERCRED`), checks every id and path, opens builds with no link and mounts what it checked (0132; `crates/adapters/runc/src/service.rs`). `weft-edge` reads only IPv4 addresses from the agent's list (`crates/application/src/edge_addresses.rs`) | `answers_only_the_agents_user` (`crates/adapters/runc/src/service_answers_tests.rs`); `refuses_a_process_id_that_names_a_path_before_touching_anything`, `refuses_a_build_reached_through_a_link`, `a_pin_keeps_the_folder_it_was_checked_with_when_the_agent_swaps_the_path` (`service_tests.rs`); `reads_only_ipv4_addresses_from_the_list` (`crates/application/src/edge_addresses_tests.rs`) | 0132: a bug in the service's checks is root for whoever holds `weft`. Whoever holds `weft` can put any IPv4 /32 on the default interface. |
| Misusing the app's own key (`WEFT_TOKEN`) | `wak1.` key: production may queue its own project's jobs and keep its files; a preview's reaches neither; everything else is 403 (0057, 0058) | `refuses_an_apps_key_every_operation_with_why`, `knows_no_apps_key_with_another_team_project_or_environment_written_in` (`bins/control-plane/src/http/app_key_tests.rs`); `jobs.feature`, "An app's key queues its own project's jobs from production, and does nothing else"; `blobs.feature`, "The app keeps a file with its own key, from production only" | It cannot be revoked alone (section 5). |
| An app's output leaking its variables into logs | The agent replaces every variable value of six characters or more with `[redacted]` before a line leaves the server (0008) | `redacts_every_value_longest_first_and_leaves_short_ones`, `redacts_an_apps_key_and_leaves_where_the_api_is_and_its_projects_name` (`crates/application/src/logs.rs`) | Values under six characters, and any value printed changed (encoded, split), go through. |

### 4.4 Build and server

| Threat | What stops it | Test that tries it | What is left |
| --- | --- | --- | --- |
| A build or install script reading the agent's key, other builds or the agent's data | Each command in a runc container of its own, as an app's (0062; `crates/adapters/runc/src/builds.rs`) | `a_build_cannot_read_the_agents_token_another_build_or_the_agents_data`, `a_build_sees_only_its_own_processes_and_has_no_privileges` (`crates/adapters/runc/src/builds_tests.rs`) | Where runc cannot run, builds are plain processes and the agent says so (0062). |
| A link in the repository leading outside the checkout | The checkout is handed over without following links; folders outside it are refused; the agent writes nothing through a link | `gives_the_build_its_checkout_but_never_what_a_link_in_it_points_to`, `refuses_a_folder_outside_its_checkout` (`builds_tests.rs`); `writes_nothing_through_a_link_the_repository_left` (`bins/agent/src/build_hooks_tests.rs`); `never_writes_a_host_through_a_link_the_repository_left` (`bins/agent/src/hosts_tests.rs`) | — |
| A build reaching the team's running apps | A network of its own with nothing forwarded in; only the server's proxy forwarded out (0166) | `a_build_reaches_no_app_and_only_the_proxy_the_server_names` (`crates/adapters/runc/src/builds_network_tests.rs`) | The internet is open to builds; a cloud's metadata service is not (`a_build_never_reaches_a_clouds_metadata_service`, `builds_network_tests.rs` and `gvisor_tests.rs`; 0179). |
| A build that never ends or eats the server | 3 GB, two cores and 4096 processes a command; at its time limit everything it started is killed (0062, 0078) | `stops_a_build_at_its_time_limit_with_everything_it_started`, `a_build_that_uses_more_memory_than_it_may_is_stopped_and_says_so` (`builds_tests.rs`) | — |
| A preview build poisoning production's cache | Production's and previews' caches are kept apart (0079, 0106) | `keeps_production_and_previews_apart` (`crates/domain/src/build_cache.rs`) | Only the domain's rule was found tested; no agent-level test of it was found. |
| A preview build reading production's variables | A build gets its own environment's values (0006); a deploy of the production branch needs production's reach (0030) | `env.feature`, "Production and previews get their own values"; `a_deploy_of_the_projects_own_production_branch_needs_production_whatever_it_is_called` (`bins/control-plane/src/scopes_tests.rs`) | A preview runs any branch's code, from "a pull request from anyone the team takes them from" (0173). A fork's pushes deploy nothing (0032). |
| A tampered Node or package manager | Node against `SHASUMS256.txt`, packages against the registry's integrity hash (0090) | `refuses_and_keeps_nothing_of_an_archive_that_does_not_match_its_sums`, `refuses_a_package_manager_whose_hash_is_not_the_one_asked` (`crates/testkit/src/toolchains.rs`) | The sums come from nodejs.org over HTTPS; the release keys' signatures on `SHASUMS256.txt.asc` are not checked (0090). |
| An uploaded folder (`weft deploy --folder`) writing outside its place | Checked against what was packed, unpacked within limits, no entry may climb out (0096) | `an_entry_that_climbs_out_is_never_written_outside` (`bins/agent/src/archive_tests.rs`); `refuses_an_archive_that_is_not_what_was_uploaded_before_opening_it` (`bins/agent/src/folder_tests.rs`); fuzz target `upload_archive` | — |

### 4.5 Server and control plane

| Threat | What stops it | Test that tries it | What is left |
| --- | --- | --- | --- |
| A server acting as another server or team | `wsa1.<team>.<server>.<HMAC>`; another server named is 403, a changed key 401 (0041; `bins/control-plane/src/http/agent_caller.rs`) | `refuses_a_servers_key_that_says_it_is_another_server`, `refuses_a_key_changed_or_signed_by_someone_else`, `another_teams_key_naming_this_teams_server_is_turned_away`, `another_teams_server_sees_none_of_this_teams_work_routes_or_logs` (`bins/control-plane/src/http/agent_caller_tests.rs`); `install.feature`, "Each server's agent gets a key of its own, which acts for that server alone" | A taken server has what is placed on it, its team's routing table (members' logins, bypass digests, policies) and the team's bucket secret, which every server of the team is handed (`only_the_teams_own_servers_are_handed_its_bucket`, same file). |
| A copy of a server's install key, read from its cloud's `user_data`, the install's files or a terminal | `wse1.<team>.<server>.<stamp>.<HMAC>`, answered with the server's own key and refused 401, with a line in the control plane's log, once that key has been used; the store keeps per server the newest install key accepted and the newest sealed, in one statement each (0180; `crates/adapters/postgres/src/install_keys.rs`) | `an_install_key_works_until_the_servers_own_key_it_hands_over_is_used`, `refuses_an_install_key_changed_or_signed_by_someone_else`, `a_removed_servers_install_key_reaches_nothing` (`bins/control-plane/src/http/agent_caller_tests.rs`); `admits_and_seals_at_once_never_lose_the_newest_install` (`crates/adapters/postgres/src/tests_install_keys.rs`); `specs/tla/InstallKey.tla`; `install.feature`, "The key an install leaves on a server stops working once the agent has the server's own key" | Until the agent's first call, the copy acts as the server (section 5, item 13). |
| A removed server going on | The gate reads whether the key's server is retired on every call, uncached (0063) | `a_removed_servers_key_reaches_nothing` (`agent_caller_tests.rs`); `remove-server.feature`, "Weft takes itself off a server that runs nothing, and its key opens nothing after" | A key cannot be changed alone, only with `WEFT_SECRET_KEY` (0041). `WEFT_AGENT_TOKEN` is not held to the check (0063). |
| A stale agent reporting a job it no longer holds | Leases (0003; `specs/tla/JobLease.tla`) | `refuses_a_report_after_the_lease_ran_out_even_from_the_last_holder` (`crates/domain/src/job_tests.rs`) | — |
| A server publishing DNS values it should not | Only `_acme-challenge.<previews domain>`, only from the operator's own team (0101) | `refuses_another_teams_server_and_a_server_acting_as_another`, `refuses_any_other_name_and_anything_that_is_not_a_challenges_value` (`bins/control-plane/src/http/challenges_tests.rs`) | — |
| Someone on the path reading the agent's key and the variables it is sent | HTTPS (ureq with rustls) when the address is HTTPS | No test tries this | The agent takes an `http://` address (its own config tests use `http://cp`, `bins/agent/src/config.rs`). A self-hosted control plane answers plain HTTP until put behind HTTPS (0060). mTLS, which the PRD names, is not built (0003, 0041). |
| A compromised control plane taking servers over | It cannot hand a server a binary: releases are checked against Weft's key compiled into the agent (0069) | See 4.9 | It can send any build to any server, and with `WEFT_SECRET_KEY` it can open every SSH key not revoked: installs sign in as root or through `sudo -n` (0016, `install.feature`, "A user who is not root installs through sudo"). Weft keeps a server's key after install until someone revokes it (0070). |

### 4.6 Team and team

| Threat | What stops it | Test that tries it | What is left |
| --- | --- | --- | --- |
| A member reading or changing another team's things | Everything is read and written under the caller's team (0041) | `a_member_never_sees_nor_changes_another_teams_projects`, `a_member_lists_and_revokes_only_their_own_teams_tokens_and_members`, `a_member_never_sees_nor_touches_another_teams_servers`, `a_member_never_sees_nor_touches_another_teams_clouds_or_activity` (`bins/control-plane/src/http/team_tests.rs`); three scenarios "A member of another team never sees ..." in `sign-in.feature` | Isolation is in the application's queries; no database-level row rule was looked for. |
| One team's app on another team's server | Placement only on the team's own servers (0041; `specs/tla/Placement.tla`, `must-fail-teamless`; `ServerLifecycle.tla`, `must-fail-crossteam`) | `never_hands_a_server_another_teams_build_nor_places_it_there` (`crates/application/src/builds_tests.rs`) | — |
| Reading another team's private repository | An installation is linked by a fresh GitHub sign-in of an admin; a token for one repository, checked against what GitHub answered (0045) | `the_setup_url_links_nothing_until_github_says_who_is_signing_in`, `a_push_from_another_teams_installation_deploys_nothing_of_this_team` (`bins/control-plane/src/http/github_tests.rs`); `refuses_and_revokes_a_token_for_the_same_name_in_the_installations_own_account` (`crates/adapters/github/src/app_tests.rs`); `github-app.feature`, "Another team's project from the same repository gets no token" | — |
| A team's server opening another team's previews | Grants are signed by the control plane; servers hold only the public half (0014) | `refuses_a_grant_another_key_signed` (`bins/router/src/serve_session_tests.rs`) | — |
| A sealed value moved to another team's row | Sealed with its owner as context (0006, 0046) | `refuses_to_open_under_another_context`, `refuses_to_open_what_was_changed` (`crates/testkit/src/sealer.rs`) | — |
| Taking another team's names | Project names are unique on the platform (0041); a custom domain belongs to one project; the platform's own names cannot be added | `domains.feature`, "A domain belongs to one project" and "The platform's own domains cannot be claimed" | No proof of owning a custom domain is asked for: the first project to add a name holds it (section 5). |
| Sign-up abuse on a hosted control plane | Account age, daily allowances, reports and takedown, on a control plane open to sign-up, a name that reads like a brand's sign-in page refused (0088, 0089); team ids under `team_gh_` | `abuse-controls.feature` scenarios; `sign-up.feature`, "Someone whose GitHub login is "default" gets a team of their own, never the first team"; `specs/tla/SignUp.tla` | Each is off until the operator sets it (0088). |

### 4.7 Control plane and vendors

| Threat | What stops it | Test that tries it | What is left |
| --- | --- | --- | --- |
| A redirect carrying a vendor key to another host | Every client is built from its setting's address and follows no redirect (0111) | `never_follows_a_redirect_off_its_api` (`crates/adapters/{cloudflare,stripe,vercel}/src/tests.rs`), `never_follows_a_redirect_off_its_host_and_so_never_hands_the_key_there` (`crates/adapters/webrisk/src/tests.rs`), `never_follows_a_redirect_off_github_and_so_never_hands_the_apps_secret_there` (`crates/adapters/github/src/tests.rs`), `never_follows_a_redirect_off_githubs_api` (`app_tests.rs`, `pull_requests_tests.rs`), `never_follows_a_redirect_off_a_providers_host` (`crates/adapters/cloud/src/tests_redirect.rs`), `never_follows_a_redirect_off_its_endpoint` (`crates/adapters/s3/src/tests.rs`), `never_follows_a_redirect_off_its_host` (`crates/adapters/posthog/src/tests.rs`), `never_follows_a_redirect_off_its_api_and_so_never_hands_a_session_token_there` (`crates/adapters/route53/src/tests.rs`) | The allowlist is a list the control plane logs at start for the operator's firewall (`bins/control-plane/src/egress.rs`), not a wall it enforces. |
| A team pointing the control plane at its own network | Buckets, servers over SSH, productions and custom domains are reached at public addresses only, judged as connected, never through a proxy (0111, 0046) | `held_to_public_addresses_it_never_connects_to_a_private_one` (`crates/adapters/s3/src/tests.rs`); `never_connects_to_a_server_at_an_address_its_rule_refuses` (`crates/adapters/ssh/src/tests.rs`); `never_connects_to_an_address_the_domains_owner_chose` (`crates/application/src/domain_checks_tests.rs`); `never_reaches_a_private_address` (`crates/testkit/src/uptime_probe.rs`); `knows_the_public_internet_from_everything_else` (`crates/domain/src/address.rs`) | A team can still make a hosted control plane connect to any public host they name. |
| A machine in the middle of an SSH install | The host key first seen is kept and held to (0070) | `holds_to_the_host_key_it_saw_first` (`crates/testkit/src/remote_shell.rs`); `install.feature`, "A server that presents another key later is sent nothing" | The first connection is trusted as it comes. |
| Forged webhooks | GitHub's HMAC checked before the body is parsed (0007); Stripe's signature, within five minutes (0087) | `refuses_an_unsigned_a_forged_or_a_tampered_delivery`, `a_forged_uninstall_unlinks_nothing` (`bins/control-plane/src/http/github_tests.rs`); `refuses_a_delivery_not_signed_with_the_secret_or_signed_more_than_five_minutes_off` (`bins/control-plane/src/http/billing_tests.rs`) | — |
| A provider token that can do more than Weft needs | Weft names each provider's narrowest token (0171) and writes the bucket key's least-privilege policy (0046) | No test can check a token's real scope | Hetzner's narrowest token opens a whole project (0171). A team may still give a full token. |
| Mail sent in the clear | TLS from the start or STARTTLS, never without (0100) | `never_sends_in_the_clear_to_a_server_that_offers_no_starttls` (`crates/adapters/smtp/src/tests.rs`) | — |
| A vendor key shown in logs or `Debug` | Settings types hide secrets; the egress line drops a URL's user and password | `never_says_a_password_a_url_holds` (`bins/control-plane/src/egress_tests.rs`); `never_shows_a_secret_in_debug_output` (`bins/control-plane/src/config_tests.rs`); `never_shows_the_key_or_the_webhook_secret` (`bins/control-plane/src/stripe_settings.rs`) | — |

### 4.8 Person or agent and the API, CLI and MCP

| Threat | What stops it | Test that tries it | What is left |
| --- | --- | --- | --- |
| No token, a wrong one, or the wrong kind | Every operation behind the token check; tokens compared in constant time | `refuses_every_operation_without_the_token`, `compares_tokens_without_short_circuiting_on_length_alone`, `keeps_user_and_agent_tokens_apart` (`bins/control-plane/src/http/tests.rs`) | — |
| An agent token doing more than it was made for | Each operation's `Guard` in the contract (`crates/contracts/src/operations.rs`), decided by the request where it must be (`bins/control-plane/src/scopes.rs`) (0030) | `agent-tokens.feature`, "An agent token scoped to previews cannot touch production"; `a_body_that_cannot_be_read_is_taken_to_touch_production` (`bins/control-plane/src/scopes_tests.rs`); `an_agent_an_app_or_someone_off_the_team_cannot_make_a_token` (`crates/application/src/agent_tokens_tests.rs`); `an_agent_token_is_refused_billing` (`billing_tests.rs`) | — |
| A removed member going on | Every token and session is checked against membership on each request; routers drop them at their next refresh (0013, 0014, 0030) | `issues_a_token_to_a_member_only_and_stops_it_when_they_leave` (`crates/application/src/accounts_tests.rs`); `a_token_stops_on_its_last_day_when_its_maker_leaves_and_when_revoked` (`agent_tokens_tests.rs`); `a_session_acts_for_nobody_once_its_person_is_on_no_team_or_has_signed_out` (`bins/control-plane/src/http/session_tests.rs`); `sign-in.feature`, "Removing a member stops their token on the next request"; `mcp-over-http.feature`, "A token works for MCP only while its member is on the team"; `preview-sign-in.feature`, "Removing a member closes the preview to them on the router's next refresh" | — |
| Someone who left the GitHub organisation a policy lets in | What GitHub said counts for an hour; a refresh signs in again (0072; `specs/tla/MembershipRefresh.tla`) | `access-policy.feature`, "Someone removed from the organisation is kept out within the hour" | Up to an hour. |
| A token that outlives its use | Sessions 12 hours (0013), personal and MCP tokens 90 days (0066, 0161), agent tokens 30 days by default and at most 365 (0030) | `ends_a_session_after_twelve_hours`, `a_personal_token_works_for_ninety_days_then_stops` (`accounts_tests.rs`); `agent-tokens.feature`, "A token stops working on the day it runs out" | A token does not shorten when unused (0066). |
| Cross-site requests, a planted session, login CSRF | `SameSite=Lax` and an `Origin` check; `__Host-` cookies; the OAuth `state` bound to the browser (0013, 0173) | `refuses_a_change_another_site_makes_with_a_signed_in_browser` (`session_tests.rs`); `over_https_a_session_planted_under_the_plain_name_signs_nobody_in`, `signing_in_again_ends_the_browsers_previous_session` (`bins/control-plane/src/http/sign_in_tests.rs`); `sign-in.feature`, "A sign-in started in one browser cannot be finished in another" and "Signing in only ever leads back to this control plane" | — |
| An MCP client's code or token stolen, or a page driving `/v1/mcp` | Loopback redirects only, PKCE S256, a sealed code used once within 60 s, bearer tokens only, `Origin` checked (0161) | `registers_only_the_redirects_on_the_persons_own_machine_and_keeps_nothing`, `a_code_is_worth_nothing_without_its_verifier_to_another_client_or_after_its_minute`, `sends_nothing_to_a_redirect_off_the_persons_machine_or_one_never_registered` (`bins/control-plane/src/http/oauth_tests.rs`); `another_sites_page_and_a_version_it_does_not_speak_get_nothing` (`bins/control-plane/src/http/mcp_http_tests.rs`) | A client needing a web redirect is left to a later decision with its own threat model (0161). |
| `weft login` handing its token to the wrong program | The CLI takes only the answer with its own `state`; its token file is `0600` (0013) | `takes_only_the_answer_carrying_its_own_state` (`bins/cli/src/login.rs`); `keeps_a_token_per_control_plane_and_forgets_one` (`bins/cli/src/credentials.rs`) | — |
| Script injected into the dashboard | A Content-Security-Policy naming each inline script and style by its hash (0120) | `names_each_inline_script_and_style_by_its_hash_and_nothing_inline_else` (`bins/control-plane/src/http/page_policy_tests.rs`); `specs/features/dashboard/page-policy.feature` | Apps' own pages carry only the headers the app sets (`tools/zap/accepted.tsv`). |
| A change nobody can trace | Every successful change in the activity log under who made it, agent tokens named, every SSH session written as it begins and ends (0029, 0030) | `audit.feature`, "A change is written down under who made it"; `agent-tokens.feature`, "The activity log says which agent token made a change, and whose it is"; `ssh-sessions.feature` | Reads and refused requests are not written (0029). |

### 4.9 Release and update channel

| Threat | What stops it | Test that tries it | What is left |
| --- | --- | --- | --- |
| A binary that is not Weft's, from a control plane or a mirror | The agent and the runtime service take a release only if `SHA256SUMS.sig` checks against the key compiled in and the archive matches (0069, 0132; `bins/agent/src/releases.rs`) | `refuses_a_release_signed_with_any_key_but_wefts`, `refuses_an_archive_changed_after_its_sums_were_signed` (`bins/agent/src/releases_tests.rs`); `refuses_a_release_signed_with_any_key_but_wefts`, `never_goes_back_to_an_older_release` (`bins/agent/src/runtime_update_tests.rs`); `agent-updates.feature`, "A server refuses a release signed with any other key, and the rollout halts" | An agent built without the key takes no update (0069). |
| A bad release reaching every server | Canary 1%, early 10%, then all; one unhealthy server halts it; three failed starts go back by themselves (0069; `specs/tla/AgentUpdate.tla`) | `agent-updates.feature`, "A server that goes back from the release halts the rollout, and the others that took it go back"; `halts_when_a_server_goes_back_keeping_only_the_start_of_why` (`bins/control-plane/src/http/agent_updates_tests.rs`) | Healthy means calling in: a release that breaks apps but calls in passes the canary, with no soak (0069). |
| Someone else pulling the kill switch, or stopping it | Rollout and halt are the operator's alone (0069) | `only_the_operators_token_sees_or_halts_the_rollout` (`agent_updates_tests.rs`); `agent-updates.feature`, "Only the control plane's operator may halt a rollout" | — |
| A first install from a tampered download | `install.sh`, `self-host.sh` and the SSH install check each archive against the release's `SHA256SUMS` (0060; `crates/application/src/install.rs`, `install/*.sh`) | `checks_the_release_against_its_checksums_before_installing_any_of_it` (`crates/application/src/install_tests.rs`); `refuses_a_download_that_does_not_match_its_checksum` (`bins/cli/src/install_tests.rs`) | The sums come from the same place as the archive, and these scripts do not check Weft's signature; build provenance can be checked by hand with `gh attestation verify` (0060). |
| A setting breaking out of the install script, or secrets on a command line | Settings checked; secrets inside the script, never arguments | `refuses_a_setting_that_could_break_out_of_the_script`, `carries_secrets_inside_the_script_never_as_arguments`, `never_shows_the_agents_token_in_debug_output` (`install_tests.rs`); Semgrep rule `shell-script-built-from-values` | — |
| The release key or workflow itself taken | The key is a repository secret; the workflow refuses to publish without it (0069) and before three heavy suites pass on the commit (0174) | No test tries this | Whoever holds the key ships an update every agent takes. No way to change the compiled-in public key short of installing again was found (unverified). No release has been published yet (`ROADMAP.md`). |

## 5. Known gaps

Each is stated as the code is today, with where it is tracked. "Not tracked" means no record of it was found.

1. **A change of `WEFT_SECRET_KEY` waits on people to end.** Values are sealed again and servers handed new keys by
   themselves, but a deployment in service built before the change keeps an app key under the old one until its team
   or the operator deploys it again, and ending the change before then cuts it off from Weft's API and its jobs
   (`weft secret-key status` lists them).
   A copy of the database taken before the change still opens under the old key. Values are not kept in an outside
   key store. Tracked: 0176, "What this leaves for later".
2. **A server's key cannot be changed alone**; removing the server stops it (0041, "Consequences"; 0063).
3. **An app's own key cannot be revoked alone** (0057; `docs/self-hosting.md`).
4. **One share link cannot be stopped alone**: `weft access deny <project> share-links` stops them all (0020;
   `docs/self-hosting.md`).
5. **Bypass tokens never run out**; they work until revoked (0019; no expiry in `crates/contracts/src/bypass.rs`).
   Not tracked as a gap.
6. **A failed server's apps start elsewhere, but most apps run on one server at a time.** Only a busy production
   spreads over other servers (0178); previews, private projects and a quiet production run on one. Such an app's
   visitors reach nothing from the moment its server fails until another server serves it: about a minute and a half
   at most, and longer for an app no other server has room for (0177; `docs/self-hosting.md`, "A server goes
   offline"). A production with a serving spread keeps it serving meanwhile, to visitors whose resolver hands them its
   address, and the spread becomes its home (0178, `specs/features/spreads.feature`).
7. **Weft's own name server needs a control plane up.** Records last 60 s, so visitors stop finding apps by name about
   a minute after the last control plane stops; custom domains and `sslip.io` names are not affected
   (`docs/self-hosting.md`, "The control plane is down").
8. **No external pentest yet** (`ROADMAP.md`, phase 4 and "For GA"; 0120, 0174).
9. **No mTLS between agent and control plane**: a bearer key over HTTPS, and the agent accepts `http://` (0003, 0041;
   `bins/agent/src/config.rs`).
10. **A self-hosted control plane speaks plain HTTP until put behind HTTPS**: tokens and sessions cross the network in
    the clear (0060, "What this leaves for later"; `docs/self-hosting.md`, "One command").
11. **No general seccomp profile**: only io_uring is refused (0047, "Consequences";
    `crates/adapters/runc/src/config.rs`). gVisor is opt-in (0107).
12. **Apps and builds reach the internet freely** (0108: "Outbound is not limited"; 0166). Not tracked as a gap.
13. **An install key works until the agent has used the server's own key** (0180). A copy taken from a cloud's
    `user_data`, the install's environment file or a terminal before the agent's first call acts as the server until
    then (seconds, on an install that runs). A script made and never run keeps a key that works until a later install
    of that server is used. The server's own key, kept in the agent's data folder, is a bearer key until key pairs
    replace it (0180, "Consequences").
14. **A custom domain needs no proof of ownership**: on a shared control plane, one team can hold a name another team
    owns until it is removed. Not tracked. Whether anything else stops it being served was not settled.
15. **The control plane's refusals and reads are not in the activity log** (0029). The PRD's "every allow and deny" is
    met for previews (0059), not for the API.
16. **Previews and the Public Suffix List**: the hosted previews domain is "to be" on the list (0173); whether it is
    listed today cannot be read from the repo. Self-host's default shares a site with the apps (0173).
17. **First installs check sums, not Weft's signature** (`crates/application/src/install.rs`, `install/*.sh`). Not
    tracked as a gap.
18. **Root on every server holds two helpers that act on what the `weft` user writes**: the runtime service (0132,
    which says so) and `weft-edge` (0086).
19. **SSH keys stay after install** until a person revokes them (0070); the control plane holds a root or `sudo` way
    into each such server. The PRD's "SSH keys idle after install" holds (nothing routine uses SSH:
    `ssh-sessions.feature`), "revocable" holds, revoked by default does not.
20. **No request rate limit on the control plane's API** was found (a search found only the daily allowances and the
    alert mail cap). Unverified whether one is meant to sit in front.
21. **No HSTS header** was found in the router or control plane code (a search). Unverified whether one is meant.
22. **An app can fill its server's disk**: writes are measured and reported (0082); a search of the code found no
    limit on them. Not tracked.

## 6. How it is held

- **The rule.** `CLAUDE.md`, "Testing standards": "A security claim needs a test that tries the attack". The tests
  named in section 4 are those tests; a row that says "No test tries this" breaks the rule or names a claim that is
  not made.
- **Static gates** (`cargo xtask check` and CI):
  - Secret scan, `secrets` in `xtask/src/scan.rs`: private key headers, AWS access key ids, GitHub tokens (`ghp_`,
    `github_pat_`), Stripe live keys, Slack bot tokens, in every file git would commit.
  - The Rust rule pack (`.unslop/ast-grep/rules/`, decision 0130): `secret-in-log` (a value named as a secret in
    what prints, logs or raises), `lock-taken-twice`, `job-queue-untraced`.
  - Semgrep (`.semgrep/`, decision 0119): `secret-in-derived-debug`, `secret-compared-with-eq`,
    `tls-verification-off`, `shell-script-built-from-values`, `sql-built-at-run-time`, `world-writable-mode`,
    `random-not-from-the-os`, `blocking-call-in-async`, `workflow-expression-in-run`, `html-from-a-string`,
    `astro-set-html`; each with a fixture. CI reads the files a change touches.
  - Clippy (`Cargo.toml`, `[workspace.lints]`): `unsafe_code` forbidden; `unwrap_used`, `expect_used`, `panic`,
    `todo`, `unimplemented`, `dbg_macro`, `indexing_slicing` denied outside tests.
  - cargo-deny (`.unslop/deny.toml`): RustSec advisories and yanked crates, permissive licences only, no unknown
    registry or git source, no wildcard versions; run when a manifest changes, and against today's advisories on
    demand (`heavy.yml`, `advisories`).
  - Architecture (`architecture.json`): vendor SDKs only in adapters; no I/O in the pure layers.
- **Models** (`specs/tla`, TLC on every change to a spec): `AuthSession`, `MembershipRefresh`, `SignUp`, `SshKey`,
  `AgentUpdate`, `CallerPorts`, `Placement` (`must-fail-teamless`), `ServerLifecycle` (`must-fail-crossteam`),
  `JobLease`.
- **Heavy suites** (on demand, `.github/workflows/heavy.yml`, decision 0114):
  - ZAP (`tools/zap-scan.sh`, decision 0120): every API operation with the operator's token, the dashboard, and the
    router's site, app and protected preview. Medium risk or more fails it, unless `tools/zap/accepted.tsv` accepts
    it; it accepts two today, both on apps' hosts only (10038, no CSP of Weft's on an app's pages; 10020, no frame
    rule). ZAP is not among the suites a release waits on (0174).
  - Fuzzing (`fuzz/fuzz_targets`, decision 0117): `agent_protocol`, `config_files`, `proxy_header`, `query`,
    `request_values`, `route_pattern`, `upload_archive`, `url_path`. Their seeds run in every affected CI run
    (`crates/fuzz`); 20 minutes each on demand.
  - The chaos suite (`tools/chaos-test.sh`), the VM matrix (`tools/vm-test.sh`) and the upgrade test also exercise
    lockdown, isolation and the update path on real machines.
- **By hand**: `docs/e2e.md` records attacks run end to end (for example flow 63, an app's port asked from outside;
  flow 142, two apps asking for each other and the control plane on `127.0.0.1`).
