#!/bin/sh
# Makes localhost/weft-try-cft:158, a stand-in for Chrome's image in Weft's cloud development sandbox, which saves
# pulling chromedp's (decision 0084; that one draws here too): Ubuntu 24.04 with the sandbox's own Chrome for
# Testing headless shell at /headless-shell/headless-shell, the host's copies of the libraries it loads, and the
# host's fonts. Run as root (buildah), then start the agent with WEFT_SCREENSHOT_IMAGE=localhost/weft-try-cft:158
# (docs/e2e.md, flow 72). It goes among what Weft's own builds left on the agent whose data folder is the first argument
# (/tmp/weft-e2e/data-a unless given), where the next of them finds it. For hand runs only; never published.
set -eu
OWN="${1:-/tmp/weft-e2e/data-a}/image-builds/weft"
mkdir -p -m 700 "${OWN%/*}" "$OWN"
buildah() { command buildah --root "$OWN/store" --runroot "$OWN/run" "$@"; }
CFT=/opt/pw-browsers/chromium_headless_shell-1243/chrome-headless-shell-linux64
C=$(buildah from -q docker.io/library/ubuntu:24.04)
M=$(buildah mount "$C")
mkdir -p "$M/headless-shell"
cp -a "$CFT/." "$M/headless-shell/"
mv "$M/headless-shell/chrome-headless-shell.real" "$M/headless-shell/headless-shell"
for lib in $(ldd "$M/headless-shell/headless-shell" | awk '/=>/ {print $3}'); do
  [ -e "$M$lib" ] || { mkdir -p "$M$(dirname "$lib")"; cp -L "$lib" "$M$lib"; }
done
for f in libsoftokn3.so libsoftokn3.chk libfreeblpriv3.so libfreeblpriv3.chk libfreebl3.so libnssckbi.so libnssdbm3.so libnssdbm3.chk; do
  cp -L "/usr/lib/x86_64-linux-gnu/$f" "$M/usr/lib/x86_64-linux-gnu/$f"
done
mkdir -p "$M/usr/share/fonts"
cp -a /etc/fonts "$M/etc/"
cp -a /usr/share/fonts/. "$M/usr/share/fonts/"
buildah umount "$C" >/dev/null
buildah commit -q --rm "$C" localhost/weft-try-cft:158
