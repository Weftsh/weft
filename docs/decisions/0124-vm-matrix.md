# 0124: The VM matrix boots each supported system's own cloud image with QEMU, on a GitHub runner

Date: 2026-12-08. Status: accepted.

## Question

The PRD's testing strategy has an integration level above the features: "SSH install → agent → build → route →
freeze → wake on real VMs", a VM matrix run on demand and before each release. The features prove the promises
against the real control plane with fakes behind it, and the upgrade, load, chaos and timed suites (decisions 0116,
0118, 0121, 0123) run the real binaries, but all of them on the machine they run on: a GitHub runner, Ubuntu's newest.
Weft supports Ubuntu 24.04 or later and Debian 13 or later (decision 0091), and nothing tried an install on any system
but the runner's, nor on a machine as a customer's new server is: booted from its provider's image, its first boot
still settling. Where do the machines come from, and what is tried on each?

## Decision

- **Each system's own cloud image, booted with QEMU.** Ubuntu publishes cloud images of 24.04 and 26.04
  (cloud-images.ubuntu.com) and Debian of 13 (cloud.debian.org): the images DigitalOcean, Hetzner and Vultr build
  theirs from, set up at first boot by cloud-init as theirs are. The script downloads the current one, checks it
  against the sums its site publishes beside it, and boots it under a disk of its own, so the image stays as published.
  GitHub's runners have KVM, so a machine boots in seconds and runs at the runner's speed; the same script runs
  without KVM, emulated, which is how it was tried in this cloud sandbox. No cloud account and no money: a matrix that
  needs nothing but a runner can be run before every release.
- **Set up as a provider sets up a server.** cloud-init reads its settings from a server of the test's own (NoCloud,
  named on the machine's SMBIOS serial): Weft's key for root, as a server's owner adds it or a cloud's user data puts
  it, and a key of the test's own, used only to read the machine's logs when a step fails and to look at the app's
  process. The server is connected first (`weft servers connect`), so Weft's key exists before the machine does.
  Nothing waits for the first boot to settle: the install starts as soon as the machine takes Weft's key, as a person
  connecting a new server would start it, apt's own first-boot runs and all.
- **The whole way a server meets Weft**, `specs/features/vms.feature` (`@vms`), carried out by `tools/vm-test.sh`
  as the other heavy suites carry out theirs, every step held to the script word for word: installed over SSH by a
  control plane on the runner, which the machine reaches through QEMU's user network as 10.0.2.2; its agent calling
  in; an app deployed from a folder and answering through the machine's router; its process in a mount namespace of
  its own and a cgroup with a memory limit; frozen a minute after nobody opens it, its process gone; and woken by the
  next visitor, who is answered by it.
- **The release as customers get it.** This tree built for the musl target, static as the Release workflow builds
  it, packed and signed with a key made for the test, and served to the machine as GitHub serves a release's files,
  so one build runs on every system whatever its C library.
- **One job per system** in `.github/workflows/heavy.yml` (`-f suites=vms`), side by side, each on a runner of its
  own. A cloud's vendor data may be handed to the machine (`WEFT_VM_VENDOR_DATA`) for a network that needs settings
  of its own; on GitHub's runners there are none.

## The first runs that passed

In this cloud sandbox, with no KVM, so emulated, each system's current image (its apt sent through the sandbox's HTTPS
proxy by vendor data, as the sandbox reaches the internet only through it):

| | Ubuntu 24.04.5 LTS | Ubuntu 26.04.1 LTS |
| --- | --- | --- |
| SSH, after the machine booted | 174.5 s | 193.8 s |
| Installed, its agent calling in, after the install began | 427.5 s | 497.6 s |
| The app answering through the router, after the deploy began | 6.7 s | 6.1 s |
| Frozen, after it was allowed to freeze after a minute | 74 s | 77 s |
| Woken and answering its visitor, after they asked | 3.3 s | 3.1 s |

On both, the app's process was in a mount namespace of its own, in
`/system.slice/weft-agent.service/<project>.<revision>.web` with `memory.max` 536870912, and gone once it froze.

On GitHub's runners, with KVM (heavy run 47980398993, at `bb92ead`), every system passed every step:

| | Ubuntu 24.04.5 LTS | Ubuntu 26.04.1 LTS | Debian 13 (trixie) |
| --- | --- | --- | --- |
| SSH, after the machine booted | 16.0 s | 25.5 s | 21.8 s |
| Installed, its agent calling in, after the install began | 30.8 s | 28.8 s | 51.0 s |
| The app answering through the router, after the deploy began | 0.6 s | 0.6 s | 0.6 s |
| Woken and answering its visitor, after they asked | 0.1 s | 0.1 s | 0.1 s |

The first Debian 13 runs failed, which is what the matrix is for: the installed agent, which is not root, ran every
app and build as a plain process of its own user, because runc could not make a container in its user namespace.
Debian 13's `/etc/resolv.conf` is on `/run`, mounted `noexec`; the kernel will not let a remount in a user namespace
drop a flag the source's mount has; and runc before 1.2, Debian 13's, remounted the read-only file with only the
flags it was asked for. What a container only reads is now mounted `noexec` too (`bb92ead`). The script prints how
the agent says it runs apps and builds, and the agent's last words when a step fails, so the next such finding names
its cause in the run's own log.

## Consequences

- arm64 is in the matrix too (`vms-arm64`), as the PRD's matrix names it. The release is built for arm64 on an x86-64
  runner, as the Release workflow builds it (jemalloc for 64 KiB pages included), and packed with the control plane and
  CLI for arm64; each system's own arm64 image then boots on GitHub's arm64 runner (`ubuntu-24.04-arm`), on QEMU's
  `virt` machine with UEFI. That runner has had no `/dev/kvm` in any run, so the job says so and the machine is
  emulated on its own architecture, which is far quicker than arm64 emulated on x86-64: as a Neoverse N1 (the
  processor of Hetzner's arm64 servers and AWS's Graviton2) with as many processors as the runner, four at most, and
  QEMU's own pointer authentication (`pauth-impdef=on`), where QEMU's `max` processor, with the architected cipher
  each signed return address costs and SVE, took the installs past their limit; and its network card looks for no
  option ROM, which UEFI does not need. An emulated machine is given four times as long for each wait (`slow` in
  `tools/vm-test.sh`); the install's own limit, 600 s in the control plane, stays as a server is held to it. In this
  sandbox, which has no KVM, an emulated x86-64 Ubuntu 24.04 ran the whole scenario that way: SSH 164 s after it
  booted, its agent calling in 399 s after the install began, the app answering 3.5 s after its deploy and waking
  3.4 s after its visitor asked.
- On the arm64 runner, emulated (heavy run 48355641321, at `10dd04f`), every system passed every step, beside the
  three x86-64 ones on theirs:

  | | Ubuntu 24.04.5 LTS | Ubuntu 26.04.1 LTS | Debian 13 (trixie) |
  | --- | --- | --- | --- |
  | SSH, after the machine booted | 150.8 s | 178.9 s | 59.1 s |
  | Installed, its agent calling in, after the install began | 443.9 s | 455.8 s | 162.0 s |
  | The app answering through the router, after the deploy began | 4.5 s | 4.5 s | 2.2 s |
  | Woken and answering its visitor, after they asked | 3.3 s | 3.2 s | 1.3 s |

  The red runs before it found two things that were Weft's, not the machine's. A woken app that took more
  than 30 s to restore had the router's 503 ("still starting ... try again in a moment", with `Retry-After`), as any
  program does that is not a browser; the step took that for the end of the wake, and now asks again as it is told,
  as a program should. And Ubuntu 26.04's install ran out of its ten minutes twice: Ubuntu runs needrestart after
  every apt run, and its APT hook restarts on its own each of the server's services whose libraries changed, which are
  not Weft's to restart, and CRIU went in an apt run of its own, which ran needrestart and dpkg's triggers again. The
  install now suspends needrestart (`NEEDRESTART_SUSPEND=1`) and installs CRIU in its one apt run (`10dd04f`); a
  server's own services take the new libraries at their next start. When a step fails, the log holds the project's
  own log and, from the machine, any CRIU or `runc restore` still running, what apt has run and for how long, and
  what the machine was busy with.
- Debian's images could not be fetched from this sandbox (cloud.debian.org is out of its reach), so Debian 13 is
  tried on GitHub's runners alone; a fix for it is tried here against the part of Debian's system it is about (as
  runc 1.1 was, unpacked from Ubuntu's archive) before the matrix runs again.
- The control plane and the machine are on one runner, so SSH and the agent's calls cross QEMU's network, not the
  internet; a server across the world from its control plane is not tried. The timed suite holds the install to two
  minutes (decision 0123); this one records how long each step took on each system and holds none of them to a limit.
