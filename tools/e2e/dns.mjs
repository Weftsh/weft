#!/usr/bin/env node
// A stand-in for the DNS a visitor's machine asks, for the flows in docs/e2e.md (decision 0098): custom domains as
// their owners' DNS providers would answer for them, over UDP, so a control plane checks them as it would on the
// internet. Nothing is answered until a test sets it, as an owner would make a record:
//   POST /_stand-in/records  {"name": "www.shop.example.com", "cname": "shop-<scope>.weft.localhost"}
//   POST /_stand-in/records  {"name": "shop.example.com", "a": ["127.0.0.1"]}        (and "aaaa": [...])
//   POST /_stand-in/records  {"name": "_weft.shop.example.com", "txt": ["weft-verify=..."]}   (TXT, decision 0182)
//   POST /_stand-in/records  {"name": "down.example.com", "servfail": true}         (DNS gives no answer either way)
//   POST /_stand-in/records  {"name": "silent.example.com", "silent": true}         (its name servers never answer)
//   POST /_stand-in/records  {"name": "www.shop.example.com"}                         (takes the record away)
// A name with no record is answered NXDOMAIN; a CNAME is answered with the records of where it leads, where this
// holds them. GET /_stand-in/asked lists every question, in order. Never for production: point a control plane at it
// with WEFT_DOMAIN_RESOLVER=127.0.0.1:5354.
// Usage: node tools/e2e/dns.mjs [dns port] [http port]   (5354 and 4708 by default)

import dgram from "node:dgram";
import http from "node:http";
import net from "node:net";

const [dnsPort = "5354", httpPort = "4708"] = process.argv.slice(2);
const records = new Map();
const asked = [];
const TYPES = { 1: "A", 5: "CNAME", 16: "TXT", 28: "AAAA" };

const key = (name) => name.replace(/\.$/, "").toLowerCase();

/** The question in a query: its name, where the name ends, and its type. */
function question(query) {
  const labels = [];
  let at = 12;
  while (at < query.length && query[at] !== 0) {
    labels.push(query.subarray(at + 1, at + 1 + query[at]).toString("latin1"));
    at += 1 + query[at];
  }
  return { name: labels.join("."), end: at + 5, type: query.readUInt16BE(at + 1) };
}

function encodeName(name) {
  const parts = key(name).split(".").filter(Boolean).map((label) => Buffer.concat([Buffer.from([label.length]), Buffer.from(label, "latin1")]));
  return Buffer.concat([...parts, Buffer.from([0])]);
}

function rr(name, type, data) {
  const head = Buffer.alloc(10);
  head.writeUInt16BE(type, 0);
  head.writeUInt16BE(1, 2);
  head.writeUInt32BE(60, 4);
  head.writeUInt16BE(data.length, 8);
  return Buffer.concat([encodeName(name), head, data]);
}

/** A TXT record's data: the value as character-strings of 255 bytes at most, as DNS carries a long one. */
function text(value) {
  const bytes = Buffer.from(value, "utf8");
  const strings = [];
  for (let at = 0; at < bytes.length || strings.length === 0; at += 255) {
    const piece = bytes.subarray(at, at + 255);
    strings.push(Buffer.from([piece.length]), piece);
  }
  return Buffer.concat(strings);
}

function address(text, family) {
  if (family === 4) return Buffer.from(text.split(".").map(Number));
  const full = text.includes("::") ? expand(text) : text.split(":");
  return Buffer.concat(full.map((group) => { const b = Buffer.alloc(2); b.writeUInt16BE(parseInt(group || "0", 16)); return b; }));
}

function expand(text) {
  const [left, right] = text.split("::");
  const l = left ? left.split(":") : [];
  const r = right ? right.split(":") : [];
  return [...l, ...Array(8 - l.length - r.length).fill("0"), ...r];
}

/** The answer records for `name` of `type`, following CNAMEs this holds, and the response code. */
function answers(name, type) {
  const found = [];
  let at = key(name);
  for (let hops = 0; hops < 8; hops += 1) {
    const record = records.get(at);
    if (!record) return { code: found.length ? 0 : 3, found };
    if (record.servfail) return { code: 2, found: [] };
    if (record.cname) {
      found.push(rr(at, 5, encodeName(record.cname)));
      at = key(record.cname);
      continue;
    }
    if (type === 1) for (const a of record.a ?? []) found.push(rr(at, 1, address(a, 4)));
    if (type === 28) for (const a of record.aaaa ?? []) found.push(rr(at, 28, address(a, 6)));
    if (type === 16) for (const value of record.txt ?? []) found.push(rr(at, 16, text(value)));
    return { code: 0, found };
  }
  return { code: 2, found: [] };
}

function respond(query) {
  const { name, end, type } = question(query);
  asked.push({ name: key(name), type: TYPES[type] ?? String(type) });
  if (records.get(key(name))?.silent) return undefined;
  const { code, found } = answers(name, type);
  const header = Buffer.alloc(12);
  query.copy(header, 0, 0, 2);
  header.writeUInt16BE(0x8180 | code, 2);
  header.writeUInt16BE(1, 4);
  header.writeUInt16BE(found.length, 6);
  return Buffer.concat([header, query.subarray(12, end), ...found]);
}

const udp = dgram.createSocket("udp4");
udp.on("message", (query, from) => {
  if (query.length < 17) return;
  const answer = respond(query);
  if (answer) udp.send(answer, from.port, from.address);
});
udp.bind(Number(dnsPort), "127.0.0.1");

// The same over TCP, for a resolver that asks again there.
net.createServer((socket) => {
  socket.once("data", (data) => {
    const answer = respond(data.subarray(2));
    if (!answer) return;
    const length = Buffer.alloc(2);
    length.writeUInt16BE(answer.length);
    socket.end(Buffer.concat([length, answer]));
  });
}).listen(Number(dnsPort), "127.0.0.1");

const send = (res, status, body) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
};

http.createServer((req, res) => {
  if (req.method === "GET" && req.url === "/_stand-in/asked") return send(res, 200, asked);
  if (req.method !== "POST" || req.url !== "/_stand-in/records") return send(res, 404, { error: "not here" });
  let body = "";
  req.on("data", (chunk) => (body += chunk));
  req.on("end", () => {
    let record;
    try {
      record = JSON.parse(body);
    } catch {
      return send(res, 400, { error: "not JSON" });
    }
    if (typeof record.name !== "string" || !record.name) return send(res, 400, { error: "a record has a name" });
    const { name, ...rest } = record;
    if (Object.keys(rest).length === 0) records.delete(key(name));
    else records.set(key(name), rest);
    send(res, 200, { name: key(name), ...rest });
  });
}).listen(Number(httpPort), "127.0.0.1", () => {
  console.log(`DNS stand-in on 127.0.0.1:${dnsPort} (UDP and TCP), records set at http://127.0.0.1:${httpPort}`);
});
