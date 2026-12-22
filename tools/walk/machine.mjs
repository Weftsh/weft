// A server to install Weft on, made of this machine (machine.sh): its own files, processes and network, at 10.91.7.2,
// where this machine is 10.91.7.1.
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import { notHere, run, HERE, SCRATCH } from "./lib.mjs";

export const [THERE, HERE_TO_IT] = ["10.91.7.2", "10.91.7.1"];
/** What the walk needs to have been given to install Weft: releases made by releases.sh. */
export const RELEASES = process.env.WALK_RELEASES;
export const released = () => RELEASES && fs.existsSync(`${RELEASES}/www/v0.2.0`) ? RELEASES : notHere("no releases to install: tools/walk/releases.sh <tree> <folder>, then WALK_RELEASES=<folder>");

export class Machine {
  constructor(name) {
    this.at = `${SCRATCH}/${name}`;
    process.on("exit", () => this.relays?.forEach((one) => one.close()));
  }
  async start() {
    const ran = await run(`${HERE}/machine.sh`, ["start", this.at], { cwd: `${process.env.WALK_TREE}/tools/e2e`, shown: "a server of its own files, processes and network", timeout: 30_000 });
    if (ran.code !== 0) notHere(`no machine to install on: ${ran.all.trim().slice(0, 300)}`);
    // What is asked of this machine's own loopback: the proxy to the internet, the stack's GitHub and its Postgres.
    const proxy = /127\.0\.0\.1:(\d+)/.exec(process.env.HTTPS_PROXY ?? "")?.[1];
    this.relays = await Promise.all([4701, 55432, ...(proxy ? [Number(proxy)] : [])].map((port) => new Promise((yes, no) => {
      const one = net.createServer((from) => {
        const to = net.connect(port, "127.0.0.1");
        for (const [a, b] of [[from, to], [to, from]]) a.on("error", () => b.destroy()).pipe(b);
      });
      one.on("error", no).listen(port, HERE_TO_IT, () => yes(one));
    })));
    // Plain HTTP to the internet, which that network has no way to of its own: apt's.
    const plain = http.createServer((asked, answer) => {
      const to = http.request(asked.url, { method: asked.method, headers: asked.headers }, (got) => got.pipe(answer.writeHead(got.statusCode, got.headers)));
      to.on("error", () => answer.destroy());
      asked.pipe(to);
    });
    await new Promise((yes, no) => plain.on("error", no).listen(3128, HERE_TO_IT, yes));
    this.relays.push(plain);
    this.env = {
      PATH: `/opt/walk:${process.env.PATH}`,
      ...Object.fromEntries(Object.entries(process.env).filter(([k]) => /^https?_proxy$/i.test(k)).map(([k, v]) => [k, v.replace("127.0.0.1", HERE_TO_IT)])),
      http_proxy: `http://${HERE_TO_IT}:3128`,
      no_proxy: `${HERE_TO_IT},127.0.0.1,localhost`, NO_PROXY: `${HERE_TO_IT},127.0.0.1,localhost`,
      ...(process.env.SSL_CERT_FILE ? { SSL_CERT_FILE: process.env.SSL_CERT_FILE } : {}),
    };
    return this;
  }
  /** Runs a script there, as root in a clean environment. */
  sh(script, { env = {}, shown = script, ...rest } = {}) {
    const set = Object.entries({ HOME: "/root", USER: "root", LOGNAME: "root", ...this.env, ...env }).map(([k, v]) => `${k}=${v}`);
    return run(`${HERE}/machine.sh`, ["in", this.at, "env", "-i", ...set, "bash", "-c", script], { shown: `there# ${shown}`, ...rest });
  }
  stop = () => run(`${HERE}/machine.sh`, ["stop", this.at], { shown: "the server goes", timeout: 30_000 });
}
