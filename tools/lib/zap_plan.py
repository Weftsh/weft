#!/usr/bin/env python3
"""Write the plan ZAP runs from tools/zap/plan.yaml, for tools/zap-scan.sh.

  python3 tools/lib/zap_plan.py tools/zap/plan.yaml <out> <folder> <site> <shop> <preview>

Fills in the free hosts (decision 0195) and the folder ZAP finds the plan in and writes its reports to: /zap/wrk under
docker, the scan's own folder for a zap.sh of your own. The plan is readable by everyone whatever the umask, since ZAP runs in its
container as another user; it holds no secret. Exit 1 when a placeholder is left.
"""

import os
import re
import sys


def main() -> int:
    source, out, folder, site, shop, preview = sys.argv[1:]
    with open(source, encoding="utf-8") as file:
        text = file.read()
    for key, host in (("SITE", site), ("SHOP", shop), ("PREVIEW", preview)):
        text = text.replace(f"__{key}_HOST__", host).replace(f"__{key}_HOST_RE__", re.escape(host))
    text = text.replace("/zap/wrk", folder)
    left = sorted(set(re.findall(r"__[A-Z_]+__", text)))
    if left:
        print(f"zap_plan: nothing fills in {', '.join(left)}", file=sys.stderr)
        return 1
    with open(out, "w", encoding="utf-8") as file:
        file.write(text)
    os.chmod(out, 0o644)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
