#!/usr/bin/env node
// A stand-in for a mail provider's SMTP relay, for the flows in docs/e2e.md (decision 0100): SMTP over TLS from the
// first byte (smtps, as on port 465), with a certificate the e2e stack's throwaway authority signed, AUTH PLAIN or
// LOGIN with one user and password, and every mail it takes written to a folder as `<n>.eml`, in the order taken.
// A mail to an address while the folder holds a file named `refuse-next` is refused (451, as a relay that cannot
// take it now), once, and the file removed. Never for production: point a control plane at it with
//   WEFT_SMTP_URL=smtps://e2e:<password>@localhost:4709 WEFT_ALERTS_FROM=alerts@weft.localhost \
//   WEFT_SMTP_CA=/tmp/weft-e2e/ca/ca.pem
// The password comes from SMTP_PASSWORD, never from the command line.
// Usage: SMTP_PASSWORD=... node tools/e2e/smtp.mjs <port> <key.pem> <cert.pem> <mail folder>

import fs from "node:fs";
import path from "node:path";
import tls from "node:tls";

const [port, keyFile, certFile, folder] = process.argv.slice(2);
const password = process.env.SMTP_PASSWORD ?? "";
if (!port || !keyFile || !certFile || !folder || !password) {
  console.error("usage: SMTP_PASSWORD=... node tools/e2e/smtp.mjs <port> <key.pem> <cert.pem> <mail folder>");
  process.exit(2);
}
fs.mkdirSync(folder, { recursive: true });
const USER = "e2e";
let taken = fs.readdirSync(folder).filter((name) => name.endsWith(".eml")).length;

const plain = (encoded) => Buffer.from(encoded, "base64").toString("utf8");
const signedIn = (user, given) => user === USER && given === password;

/// One client: its state, fed a line at a time, answering as a relay does.
function session(socket) {
  const say = (line) => socket.write(`${line}\r\n`);
  let authed = false;
  let login = null; // the user of an AUTH LOGIN under way
  let from = null;
  let to = [];
  let data = null; // the lines of a mail being sent

  const handle = (line) => {
    if (data !== null) {
      if (line !== ".") {
        data.push(line.startsWith("..") ? line.slice(1) : line);
        return;
      }
      taken += 1;
      const file = path.join(folder, `${taken}.eml`);
      fs.writeFileSync(file, `X-Envelope-From: ${from}\r\nX-Envelope-To: ${to.join(", ")}\r\n${data.join("\r\n")}\r\n`);
      console.log(`took ${path.basename(file)} for ${to.join(", ")}`);
      [data, from, to] = [null, null, []];
      return say("250 2.0.0 taken");
    }
    if (login !== null) {
      if (login === "") {
        login = plain(line);
        return say(`334 ${Buffer.from("Password:").toString("base64")}`);
      }
      const ok = signedIn(login, plain(line));
      login = null;
      authed = ok;
      return say(ok ? "235 2.7.0 signed in" : "535 5.7.8 not signed in");
    }
    const [verb, ...rest] = line.split(" ");
    const arg = rest.join(" ");
    switch (verb.toUpperCase()) {
      case "EHLO":
        say("250-weft e2e relay");
        say("250-AUTH PLAIN LOGIN");
        say("250-8BITMIME");
        return say("250 SMTPUTF8");
      case "HELO":
        return say("250 weft e2e relay");
      case "AUTH": {
        const [kind, initial] = arg.split(" ");
        if (kind?.toUpperCase() === "PLAIN" && initial) {
          const [, user, given] = plain(initial).split("\0");
          authed = signedIn(user, given);
          return say(authed ? "235 2.7.0 signed in" : "535 5.7.8 not signed in");
        }
        if (kind?.toUpperCase() === "LOGIN") {
          login = initial ? plain(initial) : "";
          return say(login ? `334 ${Buffer.from("Password:").toString("base64")}` : `334 ${Buffer.from("Username:").toString("base64")}`);
        }
        return say("504 5.5.4 not a way to sign in here");
      }
      case "MAIL":
        if (!authed) return say("530 5.7.0 sign in first");
        from = arg.replace(/^FROM:/i, "").split(" ")[0];
        return say("250 2.1.0 ok");
      case "RCPT": {
        if (!authed || from === null) return say("503 5.5.1 MAIL first");
        const refuse = path.join(folder, "refuse-next");
        if (fs.existsSync(refuse)) {
          fs.rmSync(refuse);
          console.log("refused a mail, as asked");
          return say("451 4.3.0 try again later");
        }
        to.push(arg.replace(/^TO:/i, "").split(" ")[0]);
        return say("250 2.1.5 ok");
      }
      case "DATA":
        if (to.length === 0) return say("503 5.5.1 RCPT first");
        data = [];
        return say("354 end with a line holding a dot");
      case "RSET":
        [data, from, to] = [null, null, []];
        return say("250 2.0.0 ok");
      case "NOOP":
        return say("250 2.0.0 ok");
      case "QUIT":
        say("221 2.0.0 bye");
        return socket.end();
      default:
        return say("502 5.5.2 not known here");
    }
  };

  let pending = "";
  socket.setEncoding("utf8");
  socket.on("data", (chunk) => {
    pending += chunk;
    let at;
    while ((at = pending.indexOf("\r\n")) >= 0) {
      const line = pending.slice(0, at);
      pending = pending.slice(at + 2);
      handle(line);
    }
  });
  socket.on("error", () => {});
  say("220 weft e2e relay");
}

const server = tls.createServer({ key: fs.readFileSync(keyFile), cert: fs.readFileSync(certFile) }, session);
server.listen(Number(port), "127.0.0.1", () => console.log(`smtps on 127.0.0.1:${server.address().port}`));
