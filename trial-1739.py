import os, platform, socket, subprocess, sys, tempfile, time
from pathlib import Path

print(platform.platform(), sys.version.split()[0], subprocess.check_output(["node", "--version"], text=True).strip(), flush=True)
folder = Path(tempfile.mkdtemp())
(folder / "key").write_text("wse1.made-up\n")
weft = folder / "tree/target/debug/weft"
weft.parent.mkdir(parents=True)
weft.write_text("#!/bin/sh\nexit 1\n")
weft.chmod(0o755)


def timed(name, args, **env):
    began = time.monotonic()
    said = subprocess.run(["node", *args], env={"PATH": os.environ["PATH"]} | env, capture_output=True, text=True, timeout=120)
    print(f"{name}: {time.monotonic() - began:.2f} s, ended with {said.returncode}: {said.stderr.strip()[:300]}", flush=True)


with socket.socket() as shut, socket.socket() as mute:
    for one in (shut, mute):
        one.bind(("127.0.0.1", 0))
    mute.listen()
    ports = {"bound, not listening": shut.getsockname()[1], "listening, never answers": mute.getsockname()[1], "nobody's (1)": 1}
    for name, port in ports.items():
        url = f"http://127.0.0.1:{port}"
        for _ in range(3):
            with socket.socket() as caller:
                caller.settimeout(10)
                began = time.monotonic()
                try:
                    caller.connect(("127.0.0.1", port))
                    how = "connected"
                except OSError as error:
                    how = repr(error)
                print(f"{name}: connect alone: {time.monotonic() - began:.4f} s, {how}", flush=True)
        timed(f"{name}: login.mjs", ["tools/e2e/login.mjs", "mona"], WALK_TREE=str(folder / "tree"), WEFT_E2E=str(folder / "e2e"), WALK_CP=url, WALK_GITHUB=url)
        if port == ports["listening, never answers"]:
            continue  # It waits its whole minute there, as it says it does.
        timed(f"{name}: as-server.mjs", ["tools/e2e/as-server.mjs", str(folder), "GET", "/v1/agent/routes"], WEFT_API_URL=url)
