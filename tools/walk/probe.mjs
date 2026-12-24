// What a browser that gave no picture was doing. A probe for #957, never merged.
import fs from "node:fs";
import { execSync } from "node:child_process";
const sh = (c) => { try { return execSync(c, { encoding: "utf8", timeout: 8000 }); } catch (e) { return `${e.stdout ?? ""} (${e.message.split("\n")[0]})`; } };
const read = (f) => { try { return fs.readFileSync(f, "utf8").trim(); } catch (e) { return e.code; } };
const T0 = Date.now();
export const log = (...a) => console.log(`PROBE ${new Date().toISOString()} ${((Date.now() - T0) / 1000).toFixed(1)}`, ...a);
const limited = (what, ms, p) => { const from = Date.now(); return Promise.race([p.then((x) => `ok ${typeof x === "object" && x?.length ? `${x.length} bytes` : JSON.stringify(x)}`, (e) => `ERR ${e.message.split("\n")[0]}`), new Promise((r) => setTimeout(() => r("HANGS"), ms))]).then((r) => log(what, r, `${Date.now() - from} ms`)); };
export async function autopsy(page, what) {
  log("=== NO PICTURE", what, page.url(), JSON.stringify(page.viewportSize()));
  log("load", read("/proc/loadavg"), "| cpu", read("/proc/pressure/cpu").replace(/\n/g, " "), "| mem", read("/proc/pressure/memory").replace(/\n/g, " "), "| io", read("/proc/pressure/io").replace(/\n/g, " "));
  log("mem", sh("grep -E 'MemTotal|MemAvailable|MemFree|Shmem:|SwapFree|Committed' /proc/meminfo | tr '\\n' ' '; df -h /dev/shm /tmp | tail -2 | tr '\\n' ' '"));
  const look = () => log("chromes of this walk\n" + sh(`ps -eo pid,ppid,etimes,time,pcpu,rss,stat,wchan:24,args --sort=ppid | grep chrome-headless | grep -v grep | sed -E 's#(--type=[a-z-]+).*#\\1#; s#/[^ ]*/##' | cut -c1-170`));
  look();
  for (const line of sh("pgrep -f -- '--type=gpu-process'").trim().split("\n").filter(Boolean)) log("gpu", line, sh(`for t in /proc/${line}/task/*; do echo "$(cat $t/comm) $(cat $t/wchan) $(cut -d' ' -f14,15 $t/stat | tail -c 20)"; done | sort | uniq -c`));
  await limited("same page: 1+1", 5000, page.evaluate(() => 1 + 1));
  await limited("same page: a frame", 5000, page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r(document.visibilityState)))));
  await limited("same page: size", 5000, page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.scrollHeight, innerWidth, innerHeight]));
  const cdp = await Promise.race([page.context().newCDPSession(page).catch((e) => log("cdp", e.message)), new Promise((r) => setTimeout(r, 5000))]);
  if (cdp) {
    await limited("same page: CDP viewport picture", 10_000, cdp.send("Page.captureScreenshot", { format: "png" }).then((r) => r.data));
    await limited("same page: CDP beyond viewport", 10_000, cdp.send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true }).then((r) => r.data));
  }
  const fresh = await Promise.race([page.context().newPage(), new Promise((r) => setTimeout(r, 5000))]);
  if (!fresh) log("new tab HANGS");
  else {
    await limited("new tab: goto same", 15_000, fresh.goto(page.url()).then(() => "there"));
    await limited("new tab: a frame", 5000, fresh.evaluate(() => new Promise((r) => requestAnimationFrame(() => r(1)))));
    await limited("new tab: viewport picture", 10_000, fresh.screenshot());
    await limited("new tab: full picture", 20_000, fresh.screenshot({ fullPage: true, animations: "disabled" }));
  }
  await limited("same page: full picture once more", 20_000, page.screenshot({ fullPage: true, animations: "disabled" }));
  look();
  log("dmesg", sh("dmesg | tail -15"));
}
