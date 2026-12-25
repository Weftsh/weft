# 40. Installing the CLI from a release

The release made on this machine as the Release workflow makes it, for x86-64 Linux only (the workflow's other
builds need its runners):

```sh
apt-get install -y musl-tools
WEFT_VERSION=0.1.0-rc.1 CC_x86_64_unknown_linux_musl=musl-gcc cargo build --release --locked \
  --target x86_64-unknown-linux-musl -p weft-agent -p weft-router -p weft-control-plane -p weft-cli
# packed with the workflow's own `pack` (tar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@<commit>)
# into rel/www/v0.1.0-rc.1/, with install.sh stamped by its sed line and sha256sum -- * > SHA256SUMS
python3 -m http.server 4799 --bind 127.0.0.1    # in rel/www
curl -fsSL http://127.0.0.1:4799/v0.1.0-rc.1/install.sh | \
  HOME=$REL/home WEFT_RELEASES_URL=http://127.0.0.1:4799 WEFT_INSTALL_DIR=$REL/home/.local/bin sh
```

The build took 4 min and made static-pie binaries (the CLI 4.9 MB, the control plane 15.7 MB), and `weft --version`
said `weft 0.1.0-rc.1`. Packing the CLI's archive a second time gave the same bytes. The install script, with no
`WEFT_VERSION` set, installed the release it was stamped with ("Installed weft 0.1.0-rc.1 as .../home/.local/bin/weft",
then that the folder is not on the `PATH` and how to add it). With one byte of the archive changed it said `... does not
match its SHA256SUMS (48db9c..., not 22edcc...): nothing was installed`, exited 1 and made no folder. Last run 4
December 2026.

## Last run

- Date: 2026-12-04
- Flow: Installing the CLI from a release: the four binaries built as a static musl release with `WEFT_VERSION=0.1.0-rc.1` (`weft --version` says it), packed as the Release workflow packs them (packing again gives the same bytes), with `SHA256SUMS` and the version-stamped `install.sh`, served over HTTP; `curl ... install.sh | sh` installing `weft 0.1.0-rc.1` into `~/.local/bin` and saying it is not on the `PATH`; the archive changed by one byte refused, nothing installed
- Result: Pass (decision 0060)
