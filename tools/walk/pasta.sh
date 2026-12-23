#!/bin/bash
# pasta (at /media/pasta) with each IPv6 `--address` left out, for a kernel that has no IPv6 (own-view.sh, machine.sh).
kept=()
while [ $# -gt 0 ]; do
  if [ "$1" = -- ]; then kept+=("$@"); break; fi
  if [ "$1" = --address ] && [[ "${2:-}" == *:* ]]; then shift 2; continue; fi
  kept+=("$1"); shift
done
exec /media/pasta "${kept[@]}"
