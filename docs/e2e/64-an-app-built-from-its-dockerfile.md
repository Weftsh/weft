# 64. An app built from its Dockerfile

An in-memory control plane on :4790, an agent srv_dk and its router on :8090, first both run as `wefttry`, an
ordinary user with subordinate ids (as an installed agent runs as `weft`), with data in `/tmp/wd`; then both as root,
with data in `/tmp/wr`. acme/box, a bare repository the agent reads (`WEFT_GIT_BASE=file://...`), holds a Dockerfile
and a Node server that listens on 3000 whatever `PORT` says:

```dockerfile
FROM node:22-alpine
ARG GREETING=unset
WORKDIR /app
COPY . .
RUN echo "built with GREETING=$GREETING" > /app/built.txt && chown -R node:node /app
EXPOSE 3000
CMD ["node", "server.js"]
```

```sh
weft projects create box --repo acme/box
weft env set box GREETING "hello from a build variable"
weft deploy box; weft deployments logs box <its id>
r(){ curl -s -H "Host: box.weft.localhost" "http://127.0.0.1:8090$1"; }  # weft-bare-host: own control plane (#1554)
r /hello; r /reach                   # /reach: whether 127.0.0.1:4790, the control plane, answers from inside
weft deploy box                      # again, with requests every 50 ms through the router
weft projects update box --freeze-production 1    # then wait, then r /woken
kill -TERM <agent>; r /no-agent      # then the agent again
```

As `wefttry`, the agent said "Dockerfiles are built with buildah". The build ran `buildah build` as that user: the
seven steps in the build log, the `RUN` with its `chown` through the subordinate ids, and `GREETING` as the build
argument (buildah named the variables the Dockerfile left undeclared, `WEFT_TOKEN` among them, never a value). It was
ready 9 s after the deploy, with the base image already in that user's store. Through the router: "Hello from the
image at /hello: built with GREETING=hello from a build variable; uid 0; PORT=3000; os Alpine Linux v3.25", with no
`WEFT_AGENT_TOKEN` and none of the server's folders (the `/home` it saw is the image's own, which holds `node`), and
`/reach` was refused (`ECONNREFUSED`). pasta, the holder and `node` ran as `wefttry`: the app and the holder shared one
user namespace (`0 995 1`) and one network, the app had no capabilities, and pasta listened on `127.0.0.1` alone. The
next build took 2 s on cached layers; 637 requests during the switch to it were all 200, and the old pasta, holder and
app were gone. `weft logs box` showed the app's own lines. Frozen after a minute idle, nothing of it ran; the next
request woke it in 0.16 s. Run again with the holder started through `sh` (dc92861), it was ready 4 s after the
deploy, kept answering with its agent stopped, and the agent started again kept the same processes.

As root, the first deploy failed on git's "dubious ownership" of a repository the test had left owned by `wefttry`;
owned by root, the build pulled `node:22-alpine` from Docker Hub and built, and runc refused to start it ("error
preparing rootfs: remount-private ... .weft-image/rootfs ... permission denied"). buildah had made `.weft-image` for
root alone (0700), and runc's first process, which runs as the app's user in the namespace pasta makes, could not pass
through it. The buildah adapter now makes those folders as every folder of a build is made, and the runc adapter
names a folder closed to the app's user. Then it was ready 5 s after the deploy: pasta, the holder and `node` ran as
`nobody` (namespace `0 65534 1`, no capabilities, no new privileges), held to 512 MB, one CPU and 1024 processes;
470 requests during a redeploy were all 200.

Then installed as a customer's server is: a control plane on :4790 handing out release 0.3.1 from a folder
(`WEFT_RELEASES_URL=file:///srv/releases`), and the script `weft servers install-script` prints piped to `bash`
through the systemd stand-in (`tools/e2e/systemctl`), done in 11 s. It put in buildah, passt and uidmap with the rest, made the `weft` user
and gave it subordinate ids after every range already in `/etc/subuid` and `/etc/subgid` (`weft:1000065536:65536`,
past an LXD range), and the agent, running as `weft`, said "Dockerfiles are built with buildah". The same deploy was
ready within a minute, through the router on port 80: "built with GREETING=hello from a build variable; uid 0;
PORT=3000; os Alpine Linux v3.25; agent token not seen", with pasta, the holder and `node` running as `weft`.
`weft-uninstall` stopped them all and took the user, its subordinate ids, `/var/lib/weft` and its image store with it,
leaving the control plane's own files in `/etc/weft` as they were. Last run 5 December 2026.

Run again on 22 December 2026 with decision 0220's wall, as an ordinary user and then as root, the Dockerfile given two
more steps: one adding a line to a file in `RUN --mount=type=cache,target=/cache`, one asking with `wget` for the
control plane at 127.0.0.1, for `169.254.169.254` and for `100.100.100.200`, listing the agent's data folder and
counting the variables named `WEFT_`. Both runs answered alike: ready after 8.8 s and 10.1 s; the control plane
"Connection refused", the other two "Permission denied", the data folder "No such file or directory", no such variable.
A second commit was ready in 4.6 s and 4.8 s on cached layers, the cache folder holding the first build's line; all 390
and 400 requests during it were 200; the app answered with its agent stopped, and once it was back. The same script on
`main` ran the apps as plain processes: its pasta could not give a network an IPv6 address on this kernel, which has no
IPv6, and the build step reached the control plane.

## Last run

- Date: 2026-12-22
- Flow: An app built from its Dockerfile: acme/box (node:22-alpine, an `ARG`, a `RUN chown`, `EXPOSE 3000`) built with buildah and run in runc behind pasta, by an agent run as an ordinary user, then as root, then installed by the real install script as `weft`; the build argument baked in, port 3000 reached through the router, no agent token or server folder inside, the control plane out of reach, redeploys with every request answered, frozen and woken, and `weft-uninstall` taking the user and its subordinate ids
- Result: Pass (decisions 0077, 0220)
