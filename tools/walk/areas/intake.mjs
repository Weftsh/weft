// What one caller may take of the control plane: folders near the size limit, uploads nobody asked for, connections
// that ask nothing or read nothing, and the routes anyone may call. Everyone else's work goes on through all of it.
// Covers: bins/control-plane/src/http/{uploads,feedback,callers,callers_asking,callers_table,callers_world,waits}
// Covers: bins/control-plane/src/{archives,upload_sweep,inputs,requests,visitors} crates/application/src/uploads
// Covers: crates/domain/src/upload crates/adapters/postgres/src/{uploads,room} crates/os/src/connections
// Covers: web/dashboard/src/feedback-modal
import crypto from "node:crypto";
import fs from "node:fs";
import { chromium, close, person, settled, shot, sideways, signIn } from "../browser.mjs";
import { address, api, area, ask, built, check, CP, deployFolder, deployments, done, E, equal, includes, PATIENCE, put, quietly, SCRATCH, sha256, sleep, step, until, write } from "../lib.mjs";
import { begun, connection, head, trickled } from "../sockets.mjs";
import { newcomer, server } from "../team.mjs";

area("intake", "What one caller may take of the control plane");
const MB = 1024 * 1024;
const iris = await newcomer("in-iris");
const ada = await newcomer("in-ada");
const rosa = await newcomer("in-rosa");
const otto = await newcomer("in-otto");
const m = await server(iris, { name: "m", address: "127.0.0.13" });
await chromium();
await quietly(async () => {
  await ada.signIn();
  for (const [who, name] of [[iris, "in-one"], [iris, "in-two"], [iris, "in-over"], [ada, "in-calm"], [rosa, "in-room"], [otto, "in-many"]]) {
    await who.weft(["projects", "create", name, "--repo", `acme/${name}`], { code: 0 });
  }
});
/** Asks for a place to send an archive of `bytes`. */
const place = (who, project, bytes, digest = "a".repeat(64)) => api("POST", `/v1/projects/${project}/uploads`, { token: who.token, who: who.login, body: { bytes, sha256: digest } });
/** ada at work, her browser, her session and her CLI, until `busy` ends: how many times, and what was refused. */
async function atWork(busy) {
  let going = true;
  const refused = [];
  let [times, slowest] = [0, 0];
  const page = await person();
  await signIn(page, "in-ada");
  const again = async (what, fn) => {
    while (going) {
      const from = Date.now();
      const held = await fn().catch((error) => String(error));
      if (held !== true) refused.push(`${what}: ${held}`);
      slowest = Math.max(slowest, Date.now() - from);
      times += 1;
      await sleep(400);
    }
  };
  const all = [
    again("her session", async () => (await ada.api("GET", "/v1/me")).status === 200 || "refused"),
    again("her CLI", async () => (await ada.weft("projects list")).out.includes("in-calm") || "failed"),
    again("her dashboard", async () => {
      await page.reload();
      await page.getByText("in-calm").first().waitFor({ timeout: 10_000 });
      return true;
    }),
  ];
  try {
    return await busy();
  } finally {
    going = false;
    await Promise.all(all);
    const met = page.met.splice(0);
    await page.context().close();
    globalThis.adas = { refused, times, slowest, met };
  }
}
/** What `atWork` saw, written down and held to nothing refused. */
function wentOn() {
  const { refused, times, slowest, met } = globalThis.adas;
  write(`meanwhile in-ada's browser, session and CLI ${refused.length ? `were refused: ${refused.join("; ")}` : "were each answered every time"}; the slowest took ${slowest} ms`);
  check(times > 5, `she asked only ${times} times`);
  equal(refused, [], "what she was refused");
  equal(met, [], "what went wrong in her browser");
  check(slowest < 10_000 * PATIENCE, `one of hers took ${slowest} ms`);
}

await step("two folders near the size limit, deployed at once, both go live whole, and other people's work goes on", async () => {
  const sums = {};
  for (const name of ["in-one", "in-two"]) {
    const data = crypto.randomBytes(99 * MB);
    sums[name] = sha256(data);
    put(`${SCRATCH}/${name}`, { "index.html": `<h1>${name}</h1>\n`, "data.bin": data });
  }
  const logs = { "the control plane's log": () => fs.readFileSync(`${E}/cp.log`, "utf8"), "m's agent's log": () => m.said() };
  const deploys = (name) => deployFolder(name, `${SCRATCH}/${name}`, { token: iris.token, as: iris.login, logs });
  const ran = await quietly(() => atWork(() => Promise.all(["in-one", "in-two"].map(deploys))));
  for (const [i, name] of ["in-one", "in-two"].entries()) {
    write(`${name}: weft deploy --folder ended ${ran[i].code}`);
    const one = await built(name, { token: iris.token, logs });
    const host = await address(name, { token: iris.token });
    await until(`${name} to answer`, async () => (await m.visit(host)).text.includes(name));
    const data = await quietly(() => m.visit(host, "/data.bin"));
    write(`${name} is ${one.status}, and its 99 MB file is ${data.status} and ${sha256(data.bytes) === sums[name] ? "the same byte for byte" : "another"}`);
    equal([data.status, sha256(data.bytes)], [200, sums[name]], "its large file");
  }
  wentOn();
}, { timeout: 240_000 });
await step("a folder over the limit is refused on the machine it is on, told what to leave out, and nothing is sent", async () => {
  put(`${SCRATCH}/in-over`, { "index.html": "x", "data.bin": crypto.randomBytes(101 * MB) });
  const ran = await quietly(() => iris.weft(["deploy", "in-over", "--folder", "."], { cwd: `${SCRATCH}/in-over` }));
  write(`weft deploy --folder of 101 MB ended ${ran.code}: ${ran.all.trim()}`);
  equal(ran.code, 3, "how it ended");
  includes(ran.all, "leave out what need not ship");
  equal((await deployments("in-over", { token: iris.token })).length, 0, "deployments");
  for (const name of ["in-one", "in-two", "in-over"]) fs.rmSync(`${SCRATCH}/${name}`, { recursive: true, force: true });
});
await step("an upload is looked up for whoever sends it before any of it is read, and taken once, as it was promised", async () => {
  const bytes = Buffer.from("not really an archive, but as many bytes as were promised");
  const { url } = (await place(rosa, "in-room", bytes.length, sha256(bytes))).json();
  const theirs = { token: rosa.token, who: rosa.login };
  equal((await begun("PUT", url, { length: 100 * MB })).status, 401, "with no token");
  equal((await begun("PUT", url, { token: ada.token, who: ada.login, length: 100 * MB })).status, 404, "from another team");
  equal((await begun("PUT", `${url.slice(0, url.lastIndexOf("/"))}/upl_aaaaaaaaaaaaaaaa`, { ...theirs, length: 100 * MB })).status, 404, "one nobody asked for");
  equal((await begun("PUT", url, { ...theirs, length: 100 * MB })).status, 400, "another size than was said");
  equal((await begun("PUT", url, { ...theirs, chunked: true, sent: 5000 })).status, 400, "more than was said, its size not given");
  const send = (body) => ask(`${CP}${url}`, { method: "PUT", body, who: rosa.login, headers: { authorization: `Bearer ${rosa.token}`, "content-length": body.length } });
  equal((await send(Buffer.alloc(bytes.length, "x"))).status, 400, "other bytes, as many");
  equal((await send(bytes)).status, 200, "what was promised");
  equal((await send(bytes)).status, 409, "the same again");
});
await step("a team with no bucket has 20 folders kept at once and 500 MB of them, is told so, and another team goes on", async () => {
  const answers = await quietly(async () => {
    const all = [];
    for (let i = 0; i < 20; i += 1) all.push((await place(otto, "in-many", 1000)).status);
    return all;
  });
  equal(answers, Array(20).fill(201), "twenty small ones");
  const more = await place(otto, "in-many", 1000);
  equal(more.status, 409, "one more");
  includes(more.text, "at most 20 folders");
  // What in-iris deployed above gave its room back as its builds ended.
  for (let i = 0; i < 5; i += 1) equal((await quietly(() => place(iris, "in-one", 100 * MB))).status, 201, `100 MB, ${i + 1} of 5`);
  write("in-iris, whose two folders of 99 MB were built, is given places for five of 100 MB");
  equal((await place(iris, "in-one", 100 * MB)).status, 409, "a sixth");
  equal((await place(ada, "in-calm", 1000)).status, 201, "another team's");
});
await step("a caller that asks nothing, stops half way or reads nothing is let go of; one that keeps moving is not", async () => {
  const slow = crypto.randomBytes(600 * 1024);
  const made = await quietly(async () => ({
    stops: (await place(rosa, "in-room", 5000)).json().url,
    trickles: (await place(rosa, "in-room", 50_000)).json().url,
    moves: (await place(ada, "in-calm", slow.length, sha256(slow))).json().url,
    holds: [(await place(rosa, "in-room", 95 * MB)).json().url, (await place(rosa, "in-room", 95 * MB, "b".repeat(64))).json().url],
    waits: (await place(rosa, "in-room", 95 * MB, "c".repeat(64))).json().url,
  }));
  const put_ = (one, who, at, length, more = {}) => one.socket.write(head("PUT", at, { authorization: `Bearer ${who.token}`, "content-length": length, ...more }));
  const ended = (one, seconds) => Promise.race([one.closed, sleep(seconds * 1000 * PATIENCE)]);
  const about = (one, from, to, what) => {
    write(`(a socket) ${what}: ${one.ended ? `let go after about ${from} s` : "still held"}${one.status() ? `, answered ${one.status()} ${one.body().slice(0, 200)}` : ", answered nothing"}`);
    check(one.ended, `${what}: still held after ${one.kept()} s`);
    check(one.kept() >= from - 1 && one.kept() <= to * PATIENCE, `${what}: let go after ${one.kept()} s, not ${from} to ${to}`);
  };
  const kinds = {};
  await quietly(() => atWork(() => Promise.all([
    (async () => await ended((kinds.silent = connection()), 45))(),
    (async () => {
      kinds.half = connection();
      kinds.half.socket.write("GET /v1/me HTTP/1.1\r\nhost: 127.0.0.1:4700\r\nauthoriz");
      await ended(kinds.half, 45);
    })(),
    (async () => {
      const one = (kinds.stops = connection());
      put_(one, rosa, made.stops, 5000);
      one.socket.write("x".repeat(100));
      await ended(one, 50);
    })(),
    (async () => {
      const one = (kinds.trickles = connection());
      put_(one, rosa, made.trickles, 50_000);
      await trickled(one, Buffer.alloc(50_000, "x"), 400);
      await ended(one, 5);
    })(),
    (async () => {
      const one = (kinds.moves = connection());
      put_(one, ada, made.moves, slow.length);
      await trickled(one, slow, 12 * 1024);
      await until("an answer", async () => one.status(), { timeout: 20_000, every: 100 });
      one.socket.destroy();
    })(),
    (async () => {
      const one = (kinds.unread = connection());
      one.socket.pause();
      for (let i = 0; i < 100; i += 1) one.socket.write(head("GET", "/v1/openapi.json", {}));
      await sleep(80_000);
      one.socket.resume();
      await ended(one, 5);
    })(),
    (async () => {
      // As a browser or a proxy keeps a connection it is done with for now.
      const one = (kinds.idle = connection());
      one.socket.write(head("GET", "/healthz", {}));
      await sleep(70_000);
      one.first = one.said;
      if (!one.ended) one.socket.write(head("GET", "/healthz", {}));
      await until("its second answer", async () => one.ended || one.said.length > one.first.length, { timeout: 10_000, every: 100 });
      one.socket.destroy();
    })(),
    (async () => {
      const holding = made.holds.map((at) => {
        const one = connection();
        put_(one, rosa, at, 95 * MB, { expect: "100-continue" });
        return one;
      });
      // Each is told to go on once there is room for it: from then on it holds that room.
      await until("her first two to be told to go on", async () => holding.every((one) => one.said.startsWith("HTTP/1.1 100 Continue\r\n\r\n")), { timeout: 20_000, every: 50 });
      for (const one of holding) {
        one.said = "";
        trickled(one, Buffer.alloc(3 * MB, "x"), 12 * 1024);
      }
      const one = (kinds.waits = connection());
      put_(one, rosa, made.waits, 95 * MB);
      const from = Date.now();
      const calm = Buffer.alloc(5 * MB, "y");
      const { url } = (await place(ada, "in-calm", calm.length, sha256(calm))).json();
      const sent = await ask(`${CP}${url}`, { method: "PUT", body: calm, headers: { authorization: `Bearer ${ada.token}`, "content-length": calm.length } });
      kinds.calm = { status: sent.status, took: Date.now() - from };
      await until("the third to be answered", async () => one.status(), { timeout: 80_000, every: 200 }).catch(() => {});
      one.after = (Date.now() - from) / 1000;
      kinds.holding = holding.map((held) => held.ended === undefined);
      for (const held of [...holding, one]) held.socket.destroy();
    })(),
  ])));
  about(kinds.silent, 30, 36, "a connection that says nothing");
  about(kinds.half, 30, 36, "half a request's head");
  about(kinds.stops, 30, 40, "an upload that stops after 100 bytes");
  about(kinds.trickles, 30, 45, "an upload of 400 bytes a second");
  write(`(a socket) an upload of 12 KB a second, for 50 s: answered ${kinds.moves.status()}`);
  equal(kinds.moves.status(), 200, "one that keeps moving");
  const answered = kinds.unread.said.split("HTTP/1.1 200").length - 1;
  write(`(a socket) a hundred requests whose answers are not read for 80 s: ${kinds.unread.ended && answered < 100 ? "let go, most of them never answered" : `${answered} answered`}`);
  check(kinds.unread.ended && answered < 100, `the one that reads nothing was kept, and ${answered} answered`);
  write(`(a socket) a connection asked once, idle 70 s and asked again: ${kinds.idle.said.split("HTTP/1.1 200").length - 1} answers`);
  equal(kinds.idle.said.split("HTTP/1.1 200").length - 1, 2, "answers on a connection kept for later");
  write(`(a socket) in-rosa's third upload of 95 MB, two of hers on their way at 12 KB a second: answered ${kinds.waits.status()} ${kinds.waits.body()}`);
  equal(kinds.holding, [true, true], "her first two are still on their way");
  equal(kinds.waits.status(), 503, "her third");
  check(kinds.waits.after > 55, `her third was refused after ${kinds.waits.after} s, not a minute`);
  includes(kinds.waits.body(), "send it again in a minute");
  write(`meanwhile in-ada's upload of 5 MB: answered ${kinds.calm.status}`);
  check(kinds.calm.status === 200 && kinds.calm.took < 15_000 * PATIENCE, `another team's upload: ${JSON.stringify(kinds.calm)}`);
  wentOn();
}, { timeout: 200_000 });
await step("an address that asks too much of the tools anyone may use waits, told for how long; others and signed-in people do not", async () => {
  const size = (from, tool = "vps-size", body = { framework: "next", productions: 1, previews: 2, monthly_bandwidth_gb: 50, database: "none" }, headers = {}) =>
    ask(`${CP}/api/tools/${tool}`, { method: "POST", who: "anyone", from, body: JSON.stringify(body), headers: { "content-type": "application/json", ...headers } });
  const first = await size("127.0.0.33");
  check(first.status < 500 && first.status !== 429, `the first answered ${first.status}`);
  let refused;
  let count = 1;
  await quietly(async () => {
    while (!refused && count < 200) {
      const answer = await size("127.0.0.33");
      if (answer.status === 429) refused = answer;
      else count += 1;
    }
  });
  write(`one address asks again and again: refused after ${count >= 30 && count < 40 ? "30 or a few more" : count}`);
  check(refused && count >= 30 && count < 40, `refused after ${count}`);
  const forged = await quietly(() => Promise.all(Array.from({ length: 12 }, (_, i) => size("127.0.0.33", undefined, undefined, { "x-forwarded-for": `203.0.113.${61 + i}` }))));
  check(forged.filter((a) => a.status === 429).length > 6, `of twelve that say they come from elsewhere, ${forged.filter((a) => a.status === 200).length} were answered`);
  const again = await size("127.0.0.33", "domain-check", { domain: "example.com" });
  equal(again.status, 200, "another tool, which counts for itself, from the same address");
  const wait = Number(refused.headers["retry-after"]);
  check(wait >= 1 && wait <= 60, `it says to wait ${refused.headers["retry-after"]}`);
  check((await size("127.0.0.34")).status !== 429, "another address is refused too");
  equal((await ada.api("GET", "/v1/me")).status, 200, "someone signed in");
  await sleep((wait + 1) * 1000);
  check((await size("127.0.0.33")).status !== 429, "it is refused after it waited as told");
});
const feedback = (who, message = "it works", more = {}) => who.api("POST", "/v1/feedback", { category: "idea", message, page: "/projects?x=1" }, more);
/**
 * Resolves with no turn of `who` left, and the next at least a second away: one comes back every 3 s, and the last was taken
 * within 2 s of a refusal. A machine too busy for that has it tried on the turn after.
 */
async function justFilled(who) {
  let refused = 0;
  const taken = async () => {
    const asked = Date.now();
    const { status } = await feedback(who);
    if (status === 429) refused = asked;
    return status === 204 && Date.now() - refused < 2000;
  };
  await until("a turn to come back and be taken", taken, { timeout: 20_000, every: 20 });
}
await step("feedback is taken from someone signed in, on the dashboard, 20 a minute; what else they do goes on", async () => {
  const from = Date.now();
  equal((await feedback(ada)).status, 204, "one");
  equal((await feedback(ada, "", {})).status, 400, "an empty one");
  equal((await feedback(ada, "x".repeat(9000))).status, 413, "over 8 KB");
  equal((await feedback(ada, "x", { headers: { "content-type": "application/json", origin: "https://elsewhere.example" } })).status, 403, "from another site's page");
  equal((await ask(`${CP}/v1/feedback`, { method: "POST", who: "nobody", body: "{}", headers: { "content-type": "application/json", origin: CP } })).status, 401, "from nobody");
  // One comes back every 3 s, and a busy machine may take longer than that between any two of hers.
  let taken = 1;
  const untilRefused = async () => {
    for (let status; (status = (await feedback(ada)).status) !== 429; ) {
      equal(status, 204, "one more of hers");
      taken += 1;
      const gone = Date.now() - from;
      check(taken <= 20 + Math.floor(gone / 3000), `${taken} were taken from her in ${gone} ms: more than 20, and one for each 3 s`);
    }
  };
  await quietly(untilRefused);
  check(taken >= 20, `she was refused after ${taken}, not 20`);
  await untilRefused();
  await quietly(() => rosa.signIn());
  equal((await feedback(rosa)).status, 204, "someone else's");
  equal((await ada.api("GET", "/v1/projects")).status, 200, "her projects");
  await ada.weft("projects list", { code: 0 });
});
await step("the Feedback dialog says when it is too many, keeps what was typed, and thanks someone it takes one from", async () => {
  for (const [login, width, wanted] of [["in-ada", 1280, /Too many feedback submissions/], ["in-rosa", 375, /your feedback has been sent/]]) {
    const page = await person({ width, height: width === 375 ? 812 : 900 });
    await signIn(page, login);
    await page.getByRole("button", { name: "Feedback" }).click();
    const dialog = page.getByRole("dialog");
    await dialog.waitFor();
    await dialog.getByLabel("Category").selectOption("idea");
    await dialog.getByLabel("Details").fill("A darker shade of red");
    // However long the press takes, hers goes on to the control plane only once her count was filled.
    let held;
    if (login === "in-ada") await page.route("**/v1/feedback", (route) => void (held = route));
    await dialog.getByRole("button", { name: "Send feedback" }).click();
    if (login === "in-ada") {
      await until("the dialog to send it", async () => held, { timeout: 20_000, every: 20 });
      await justFilled(ada);
      await held.continue();
    }
    await dialog.getByText(wanted).waitFor();
    await settled(page);
    await shot(page, `intake-feedback-${width}`);
    write(`(browser) ${login}, at ${width}: ${(await dialog.innerText()).replace(/\s+/g, " ")}`);
    if (login === "in-ada") equal(await dialog.getByLabel("Details").inputValue(), "A darker shade of red", "what she typed");
    equal(await sideways(page), 0, `the page scrolls sideways at ${width}`);
    equal(page.met.filter((met) => !/\b429\b/.test(met)), [], "what else went wrong in the browser");
    await page.context().close();
  }
});
await step("the Feedback dialog takes the keyboard as it opens, and gives it back as it closes", async () => {
  const page = await person({ width: 1280, height: 900 });
  await signIn(page, "in-rosa");
  const button = page.getByRole("button", { name: "Feedback", exact: true });
  await button.press("Enter");
  const dialog = page.getByRole("dialog");
  await dialog.waitFor();
  const within = () => dialog.evaluate((one) => one.contains(document.activeElement));
  check(await until("the keyboard to go into the dialog", within, { timeout: 3000, every: 50 }), "the keyboard stayed behind the dialog");
  await page.keyboard.press("Tab");
  check(await within(), "Tab went to the page behind it");
  await shot(page, "intake-feedback-keyboard");
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  check(await button.evaluate((one) => one === document.activeElement), "the keyboard is not back on the Feedback button");
  write("(browser) opened with Enter, the dialog has the keyboard; Escape closes it, and the Feedback button has it again");
  await page.context().close();
});
await close();
await m.die();
done();
