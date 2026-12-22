# 0077: Apps from a Dockerfile

Date: 2026-12-05. Status: accepted.

## Question

The PRD's v1 runs "web and worker processes as containers; any Dockerfile works", and its config precedence is
`platform.json` → `vercel.json` → Procfile → Dockerfile → framework detection. Until now a Dockerfile was ignored:
the repository was built by framework detection, or served as files. How is an app built from its Dockerfile, and
run, on a server Weft does not own?

## Decision

- **A Dockerfile in the project's directory makes it an image app**, unless `platform.json`, `vercel.json` or a
  Procfile is there too, which win, with a warning naming the Dockerfile. Framework detection fills nothing in: the
  Dockerfile says how the app is built.
- **The image is built on the server with buildah**, from the project's directory as the context, with the
  project's build variables as build arguments (as with Docker, only the `ARG`s the Dockerfile declares see them).
  Its filesystem is exported into the revision's folder (`.weft-image/rootfs`, whose folders are made as every
  folder of a build is, so the app's user can pass through them to start from it), how it runs (entrypoint, command,
  variables, working directory, exposed ports) is kept in the revision's deploy spec, and its build output goes to
  the build log. (Changed 21 December 2026: buildah writes the filesystem to a fresh folder of the agent's beside
  the checkout, whatever the project's directory is, and it is moved into the revision's folder once built, in
  place of whatever the repository has at `.weft-image`. A repository that committed `.weft-image`, or its
  `rootfs`, as a link had the image unpacked, and what was there removed, wherever the link led: another project's
  build, or the agent's own programs.) The build arguments reach buildah in a file only the agent's user can read, never on its command
  line. buildah runs as the agent's user with no daemon; the layers stay in its store on the
  server, so the next build of an unchanged Dockerfile reuses them. The PRD names rootless BuildKit: buildah reads
  the same Dockerfiles, needs no daemon, and is packaged by Ubuntu and Debian, which BuildKit is not.
- **The image runs in runc**, like every app (decision 0047), with its own filesystem as the container's root, the
  revision's own copy, which it may change; its entrypoint and command; its variables, then the project's; its
  working directory; and the files Docker gives a container at run time (`/etc/hosts`, `/etc/hostname`,
  `/etc/resolv.conf`; changed 21 December 2026: an image whose own `/etc` is a link has them where it leads in the
  image, and one whose `/etc` leads out of the image does not start, saying so). It runs as the container's root,
  which is the agent's own unprivileged user on the server (a
  user namespace when the agent is not root, the owner of its files, never root, when it is), with no capabilities.
  Every file of the image is that user's: rootless buildah exports them so, and where the agent is root, buildah
  keeps the image's owners and the agent hands every file over before the first start. The image's `USER` is not
  switched to, and a warning says so: every file is its own, so an app written for that user still runs. None of
  the server's folders, programs or `/etc` files are shown to it, and none of the agent's settings are passed: the
  image is its whole world. Its replicas share its filesystem, as other apps' replicas share their build, each with
  a `/tmp` of its own in memory. Its output is runc's, which hands it to the process directly, since an image may
  have no shell to open a file with.
- **It has a network of its own.** Many Dockerfiles listen on a port of their own (`EXPOSE 3000`), and two apps on
  one server, or two replicas of one app (decision 0035), may name the same one. Each image app gets its own
  network namespace, joined to the server by pasta (passt, packaged by Ubuntu and Debian): the router reaches it at
  `127.0.0.1` on its port from Weft's range (decision 0076), forwarded to the port it listens on inside, the lowest
  TCP port the image exposes (an image keeps them as a set, in no order), else 8080. `PORT` says that port, so an
  app that reads `PORT` and an app that listens on its own both work, and a port below 1024 (nginx's 80) is the
  app's to listen on in its own network. pasta listens on the server's loopback alone, so nothing outside reaches
  the app around the router even without the firewall, and maps nothing back (`--no-map-gw`): the app cannot reach
  the server's own loopback, where the agent, the router and the other apps listen. Its outgoing connections leave
  as the server's own, and its DNS goes through pasta's forwarder to the server's resolver. The agent counts it as
  serving once something in its network listens on its port inside: pasta answers on the server's side at once, so a
  connection there proves nothing (the check every app gets, that a socket of its own listens, read here from the
  container's own table of sockets).
- **pasta makes its namespaces, as the app's user.** pasta faces whatever the app sends, so it runs as the app's
  user, never root (the agent's own user where the agent is not root, as on an installed server), and makes them
  itself before the container is made: a user namespace whose root is the app's user and no one else, and a network
  inside it, configured before pasta runs a holder there (`sleep`) for runc to join. The holder is started through
  `sh`: pasta's profile runs only what is in `/usr/bin` or `/bin`, judged by where a link leads, and Ubuntu 26.04's
  `sleep`, from Rust's coreutils, leads elsewhere. A program of Weft's could not:
  Ubuntu, from 24.04, gives a user namespace made by an unprivileged program no capabilities, and so no network of
  its own inside, unless an AppArmor profile lets that program make one, and pasta's does. pasta and the holder stay
  as long as the app: pasta ends when the holder does, which the agent ends with the app, and both pids are kept
  beside the container. What pasta prints as it starts goes to a file under `/tmp`, the one folder its AppArmor
  profile (Ubuntu 26.04) lets it write to. The app inherits its limit on open files from runc rather than have runc
  set it from outside, which takes every capability for a namespace root does not own.
- **The rest is every app's**: its limits (decision 0047), its logs, freezing (decision 0017), replicas, moves
  between servers (decision 0071) and its build kept in the team's bucket (decision 0046), where the revision's
  image is kept with its build. A frozen image app is stopped and started again from its filesystem when woken:
  CRIU would have to save pasta's side of its network, so it is not snapshotted.
- **A server needs** buildah, passt and uidmap (the install puts them in), util-linux's `setpriv` where the agent is root
  (every Ubuntu and Debian has it), subordinate ids for the `weft` user (the install
  adds them, so a `RUN chown` in a Dockerfile works), and `/dev/net/tun` open to that user, as Ubuntu's and Debian's
  own rules leave it. Under `WEFT_RUNTIME=processes` (a laptop, the scenarios) the image's command runs as a plain
  process in its exported filesystem, with `PORT` the port the router uses, so only an app that reads `PORT` runs
  there.
- **`weft dev` still runs the folder's `dev` script** (decision 0033): a Dockerfile says how an app is built and
  run on a server, not how it is worked on, so the CLI reads no Dockerfile.

## Why

- It is what "any Dockerfile works" asks: an image built from the Dockerfile as Docker would, run with what Docker
  would give it, reached on whatever port it listens on.
- buildah and pasta both run without root and without a daemon, as the agent does, and come from the
  distribution's own archive, which is where the install takes runc and CRIU from.
- One Dockerfile is one web process by default. A project may opt into a worker-only Dockerfile deploy
  (decision 0206). Docker Compose files and a Dockerfile's `HEALTHCHECK` are not part of v1; Weft checks an
  image web app as it checks every app, by its port.

Changed 21 December 2026: the build itself has a network of its own too, in which it reaches the server's loopback and
its cloud's metadata service no more than the app does, and each project's production and previews keep their layers and
cache mounts in stores of their own (decision 0220).
