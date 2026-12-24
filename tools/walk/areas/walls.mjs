// What a Dockerfile's build and the app it makes may reach, what one project's builds leave for another's, and how a
// build ends: on a server of its own, whose builds may take half a minute.
// Covers: crates/adapters/buildah crates/adapters/runc/src/{isolation,seccomp,limits,delegation,network,builds,procs}
// Covers: crates/application/src/{image_build,build_policy} bins/agent/src/{limits,build_hooks}
// Covers: crates/domain/src/image_config crates/ports/src/image_builds
import http from "node:http";
import { address, area, built, check, deploy, done, equal, includes, lacks, notHere, push, quietly, repo, run, serves, sleep, step, until, write } from "../lib.mjs";
import { newcomer, server } from "../team.mjs";

area("walls", "What a Dockerfile's build reaches, keeps and leaves");
// The internet, as far as here: an address no private network has, with a page on it.
const internet = http.createServer((q, r) => r.end("the internet\n"));
await new Promise((yes) => internet.listen(9180, "95.217.0.15", yes));
// Asks an address as a program may: plainly, or from a socket tied to an interface, around the routes.
const probe = `import socket, struct, sys, time
def ask(address, port, how):
    family = socket.AF_INET6 if ":" in address else socket.AF_INET
    s = socket.socket(family, socket.SOCK_STREAM); s.settimeout(6); began = time.time()
    names = [name for _, name in socket.if_nameindex() if name != "lo"]
    try:
        if how == "device": s.setsockopt(socket.SOL_SOCKET, 25, names[0].encode() + b"\\0")
        if how == "index": s.setsockopt(socket.IPPROTO_IP, 50, struct.pack("!I", socket.if_nametoindex(names[0])))
        s.connect((address, port)); s.sendall(b"GET / HTTP/1.0\\r\\nHost: x\\r\\n\\r\\n"); said = "ANSWERED " + repr(s.recv(4096).split(b"\\r\\n\\r\\n")[-1][:40])
    except PermissionError as e: said = "refused: " + str(e.strerror or e)
    except socket.timeout: said = "NO ANSWER in 6 s"
    except OSError as e: said = "refused: " + str(e.strerror or e)
    return said + (" at once" if time.time() - began < 1.5 and said.startswith("refused") else "")
ASKED = [("169.254.169.254", 80, "plain"), ("169.254.169.254", 80, "device"), ("169.254.169.254", 80, "index"), ("169.254.42.42", 80, "plain"), ("100.100.100.200", 80, "device"), ("168.63.129.16", 80, "index"), ("127.0.0.1", 4700, "plain"), ("95.217.0.15", 9180, "plain"), ("95.217.0.15", 9180, "index")]
def all():
    return "\\n".join(f"{a}:{p} {how}: {ask(a, p, how)}" for a, p, how in ASKED)
if __name__ == "__main__": print("\\n".join("PROBE " + l for l in all().split("\\n")), flush=True)
`;
const app = `import http.server, probe
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        said = probe.all() if self.path == "/probe" else open("/app/kept.txt").read() if self.path == "/kept" else "boxed v1"
        self.send_response(200); self.end_headers(); self.wfile.write((said + "\\n").encode())
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(("", 3000), H).serve_forever()
`;
const FROM = "FROM docker.io/library/python:3.13-alpine\n";
// Of this run alone: while every build here shares one store, where the steps of a run before still are.
const walked = `walk-${Date.now()}`;
const Dockerfile = `${FROM}WORKDIR /app
COPY probe.py .
RUN python3 probe.py # ${walked}
RUN echo "a slow step ran" && sleep 1
RUN --mount=type=cache,id=${walked},target=/cache echo "$(date +%s%N)" >> /cache/builds && wc -l < /cache/builds > /app/kept.txt && echo "CACHED $(cat /app/kept.txt)"
COPY . .
EXPOSE 3000
CMD ["python3", "server.py"]
`;
const files = { Dockerfile, "probe.py": probe, "server.py": app };
let ian, box;
const buildLog = async (project, id) => (await quietly(() => ian.weft(["deployments", "logs", project, id, "--lines", "2000"], { code: 0, max: 1e6 }))).out;
const mine = () => ({ token: ian.token, as: "wl-ian" });
const lines = (log, wanted) => log.split("\n").filter((l) => l.includes(wanted)).map((l) => l.slice(l.indexOf(wanted)));
const reached = (said, who) => {
  const list = said.trim().split("\n").map((l) => l.replace(/^PROBE /, ""));
  write(`${who}:\n${list.join("\n")}`);
  equal(list.length, 9, `what ${who} asked`);
  for (const l of list) {
    if (l.startsWith("95.217.")) includes(l, "ANSWERED b'the internet", who);
    // Routes tell who only asks at once; a socket tied to an interface steps around them, into a firewall that drops.
    else if (l.includes(" device: ")) check(/NO ANSWER|refused/.test(l), `${who}: ${l}`);
    else check(/: refused: .* at once$/.test(l), `${who}: ${l}`);
  }
};
await step("an ask to a cloud's metadata service, or to the server itself, reaches nothing from a Dockerfile's build, however it is asked, and the internet answers", async () => {
  ian = await newcomer("wl-ian");
  box = await server(ian, { name: "s", address: "127.0.0.19", env: { WEFT_BUILD_TIMEOUT_SECONDS: "240" } });
  await repo("walled", files);
  await ian.weft("projects create walled --repo acme/walled", { code: 0 });
  const one = await deploy("walled", [], { ...mine(), timeout: 200_000 });
  const log = await buildLog("walled", one.id);
  reached(lines(log, "PROBE ").join("\n"), "a RUN step");
  equal(lines(log, "CACHED ").at(-1), "CACHED 1", "the cache mount's first use");
}, { timeout: 300_000 });
let host;
await step("the same from the app it made, and from a command run once in a copy of it", async () => {
  host = await address("walled", mine());
  const said = await quietly(() => until("the app to answer", async () => { const a = await box.visit(host, "/probe", { timeout: 30_000 }); return a.status === 200 && a; }));
  reached(said.text, "the app");
  const once = await quietly(() => ian.weft(["run", "walled", "python3 /app/probe.py"], { timeout: 90_000 }));
  equal(once.code, 0, `weft run: ${once.all.slice(0, 300)}`);
  reached(lines(once.out, "PROBE ").join("\n"), "a command run once");
}, { timeout: 200_000 });
await step("the next build starts from what the last one kept: its steps, and its cache mount", async () => {
  await repo("walled", { ...files, "server.py": app.replace("boxed v1", "boxed v2") });
  const two = await deploy("walled", [], mine());
  const log = await buildLog("walled", two.id);
  check(/using cache/i.test(log), "no step came from the cache");
  equal(lines(log, "PROBE ").length, 0, "steps run again though nothing they read changed");
  await until("v2 to be served", async () => (await quietly(() => box.visit(host))).text === "boxed v2\n");
  await repo("walled", { ...files, "probe.py": `${probe}\n# v3\n`, "server.py": app.replace("boxed v1", "boxed v3") });
  const three = await deploy("walled", [], mine());
  equal(lines(await buildLog("walled", three.id), "CACHED ").at(-1), "CACHED 2", "builds the cache mount has seen");
}, { timeout: 300_000 });
await step("another project's builds, and the same project's previews, find nothing of it: not a step, not a cache mount, not an image", async () => {
  await repo("walled2", files);
  await ian.weft("projects create walled2 --repo acme/walled2", { code: 0 });
  const other = await deploy("walled2", [], mine());
  const log = await buildLog("walled2", other.id);
  equal([lines(log, "CACHED ").at(-1), lines(log, "PROBE ").length], ["CACHED 1", 9], "another project's first build");
  const work = await repo("walled", files);
  await quietly(() => run("git", ["checkout", "-q", "-b", "idea"], { cwd: work }));
  await push(work, "walled", "idea");
  const preview = await deploy("walled", ["--branch", "idea"], mine());
  equal(lines(await buildLog("walled", preview.id), "CACHED ").at(-1), "CACHED 1", "a preview's first build");
  // By name, and by the path of the store it is in.
  const made = await quietly(() => run("find", [`${box.data}/image-builds`, "-maxdepth", "1"]));
  const store = made.out.split("\n").find((l) => /prj_\w+\.\w+$/.test(l));
  check(store, `no store of a project's own in ${made.out}`);
  for (const [what, from] of [["by its name", "localhost/weft-walled"], ["by its store's path", `containers-storage:[overlay@${store}/store+${store}/run]localhost/anything`]]) {
    await repo("walled2", { Dockerfile: `FROM ${from}\nRUN true\n`, "a.txt": what });
    const failed = await deploy("walled2", [], { ...mine(), status: "failed" });
    write(`an image of another project's, ${what}: ${failed.status}`);
  }
}, { timeout: 400_000 });
await step("a Dockerfile that leads out of the project is refused, one whose name ends in .in too, and production goes on", async () => {
  await repo("walled2", { Dockerfile: { link: "/etc/passwd" }, "docker/out": { link: "/etc/passwd" }, "a.txt": "x" });
  const led = await deploy("walled2", [], { ...mine(), status: "failed" });
  write(`a Dockerfile that is a link out of the project: ${led.error ?? led.reason ?? JSON.stringify(led).slice(0, 400)}`);
  includes(led.error ?? "", "Dockerfile", "why it failed");
  lacks(await buildLog("walled2", led.id), "root:x:0", "the build's log");
  await ian.weft("projects update walled2 --dockerfile docker/out", { code: 0 });
  const named = await deploy("walled2", [], { ...mine(), status: "failed" });
  write(`named as the project's Dockerfile, it says: ${named.error ?? named.reason ?? JSON.stringify(named).slice(0, 400)}`);
  lacks(await buildLog("walled2", named.id), "root:x:0", "the build's log");
  await ian.weft("projects update walled2 --dockerfile=", { code: 0 });
  await ian.weft("projects update walled2 --dockerfile Dockerfile.in", { code: 3 });
  const work = await repo("walled2", { "docker/Dockerfile": files.Dockerfile, "probe.py": probe, "server.py": app, Dockerfile: { link: "docker/Dockerfile" } });
  check(work, "no repository");
  await deploy("walled2", [], mine());
  write("a Dockerfile that is a link to another in the project is built");
}, { timeout: 200_000 });
const marked = async (mark) => (await quietly(() => run("pgrep", ["-f", mark]))).out.split("\n").filter(Boolean);
await step("a build past its time is stopped whole, a step in a session of its own with it, and says so; the next one builds", async () => {
  await quietly(() => box.stop(["running"]));
  box.env = { WEFT_BUILD_TIMEOUT_SECONDS: "25" };
  await box.starts();
  await repo("walled2", { Dockerfile: `${FROM}RUN (setsid sleep 7777 &) ; echo begun ; sleep 7778\n` });
  const late = await deploy("walled2", [], { ...mine(), status: "failed", timeout: 200_000 });
  write(`it says: ${late.error ?? late.reason ?? JSON.stringify(late).slice(0, 400)}`);
  await until("nothing of it to be left running", async () => (await marked("^sleep 777[78]$")).length + (await marked("buildah.*walled2")).length === 0, { timeout: 10_000 });
  write("nothing of it is left running");
}, { timeout: 300_000 });
await step("a build whose project is deleted, or whose agent is stopped, leaves nothing running; the agent builds again once it is back", async () => {
  await repo("walled3", { Dockerfile: `${FROM}RUN sleep 7779\n` });
  await ian.weft("projects create walled3 --repo acme/walled3", { code: 0 });
  await ian.weft("deploy walled3", { code: 0 });
  await until("the build to sleep", async () => (await marked("^sleep 7779$")).length > 0, { timeout: 60_000 });
  // Killed, as when a server's agent crashes: nobody is there to stop what it started until it is back.
  await quietly(() => box.stop(["running"], "SIGKILL"));
  await repo("walled3", files);
  box.env = {};
  await box.starts();
  await until("what the agent left to be stopped", async () => (await marked("^sleep 7779$")).length === 0, { timeout: 90_000 });
  write("the agent killed, and started again: the build it left is stopped");
  await until("another build of walled3 to end", async () => { await quietly(() => ian.weft("deploy walled3")); return (await built("walled3", { ...mine(), status: null, timeout: 100_000 })).status === "ready"; }, { timeout: 150_000, every: 3000 });
  equal((await box.visit(host)).status, 200, "the app that ran all along");
}, { timeout: 400_000 });
await step("a build's processes and memory are held to a limit", async () => {
  notHere("a build is held by the cgroup (of version 2) systemd hands an agent it runs, and the walk starts its agents itself: they say they run builds at a low priority alone");
});
await box.stop();
// What a build here left running is this area's to end, or the next run would find it and take it for its own.
for (const pid of await marked("^sleep 777[789]$|^buildah.*/data-s/")) try { process.kill(Number(pid), "SIGKILL"); } catch {}
internet.close();
done();
