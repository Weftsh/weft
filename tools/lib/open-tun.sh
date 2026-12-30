#!/usr/bin/env bash
# nextest runs this before the tests of `weft-adapter-runc` (`.config/nextest.toml`), which make containers where no test
# stack was started: a cloud sandbox holds the device their networks are made with for root alone (issue 2374).
set -eu

# shellcheck source=tools/lib/e2e-server.sh
. "$(dirname "$0")/e2e-server.sh"
# On stderr: nextest's stdout may be JSON that a program reads.
weft_e2e_open_tun >&2
