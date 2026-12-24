#!/usr/bin/env bash
# The plan tools/zap-scan.sh gives ZAP, written as the scan writes it: under `umask 077`. ZAP runs in its container as
# another user, so a plan only its writer can read ends the scan before it starts: "Cannot access file:
# /zap/wrk/plan.yaml" (issue 478). Run by `cargo xtask check` and by hand.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "zap_plan_test: $*" >&2; exit 1; }
mode() { stat -c %a "$1" 2>/dev/null || stat -f %Lp "$1"; } # GNU's, or a Mac's.
umask 077

site=site-ab12cd34.weft.localhost shop=shop-ab12cd34.weft.localhost preview=feature--shop-ab12cd34.preview.weft.localhost
write() { # <plan> <out> <folder>
  python3 "$ROOT/tools/lib/zap_plan.py" "$1" "$2" "$3" "$site" "$shop" "$preview"
}

# Under docker the folder is the container's; with ZAP_COMMAND it is the scan's own.
for folder in /zap/wrk "$tmp/work"; do
  out=$tmp/plan.yaml
  rm -f "$out"
  write "$ROOT/tools/zap/plan.yaml" "$out" "$folder"
  mode=$(mode "$out")
  [ "$mode" = 644 ] || fail "the plan is mode $mode, so ZAP, another user, cannot read it"
  ! grep -n '__[A-Z_]*__' "$out" || fail "a placeholder is left in the plan"
  [ "$(grep -c "reportDir: $folder\$" "$out")" = 2 ] || fail "ZAP's reports do not go to $folder"
  # Each quoted text has only escapes YAML knows, and each includePaths matches the host it is for.
  python3 - "$out" "$site" "$shop" "$preview" << 'PY' || fail "ZAP cannot read the plan's quoted texts"
import json, re, sys
plan = [line for line in open(sys.argv[1]) if not line.lstrip().startswith("#")]
quoted = [json.loads(text) for line in plan for text in re.findall(r'"(?:[^"\\]|\\.)*"', line)]
quoted += [text for line in plan for text in re.findall(r"- '([^']*)'", line)]
for host in sys.argv[2:]:
    if not any(re.fullmatch(text, f"http://{host}:8180/a") for text in quoted):
        sys.exit(f"no includePaths matches {host}")
PY
done

# A plan that was there before with another mode ends up readable too.
chmod 0600 "$out" && write "$ROOT/tools/zap/plan.yaml" "$out" /zap/wrk
[ "$(mode "$out")" = 644 ] || fail "a plan written over an older one kept its mode"

# A placeholder nobody fills in stops the scan here, not as a name ZAP cannot find.
echo 'url: http://__OTHER_HOST__:8180/' > "$tmp/unknown.yaml"
if said=$(write "$tmp/unknown.yaml" "$tmp/unknown-out.yaml" /zap/wrk 2>&1); then fail "a plan with __OTHER_HOST__ left in it was written"; fi
grep -q __OTHER_HOST__ <<< "$said" || fail "what is left in the plan is not named: $said"
echo "zap_plan_test: ok"
