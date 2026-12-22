// How much of a process's memory the bodies of requests to functions may hold (decision 0233). One process runs every
// function of a project, and a function reads its body whole more often than not (`request.json()`), so what all of them
// hold together is kept to a quarter of the memory the process may use, with a part of it only small ones may fill.
//
// Bytes are counted as they arrive, never by the length a visitor says. A function that takes its body as a stream, to
// pass it on as it comes (`request.body`, `req.pipe`), has this host hold none of it, and so nothing of it is counted.
import fs from 'node:fs';
import os from 'node:os';
import { answerFor, LEFT_MS } from './answering.mjs';

const MB = 1024 * 1024;
/** A body up to here is small: a form, or a webhook. */
const SMALL = MB;
/** How long a refused visitor may go on sending, for them to read why, before their connection is closed. */
const READ_WHY_MS = 1_000;
/** A body still coming has fallen behind once it has sent nothing for five seconds, or, those apart, has come slower than
 * this on the whole. */
const [QUIET_MS, SLOWEST] = [5_000, 256 * 1024];
/** Bytes held now: of every request's body, and of those that are not small. */
let [held, large] = [0, 0];
/** The bodies that hold them. */
const bodies = new Set();

/** The bytes of memory this process may use: its container's, which the agent may raise while it runs, or the machine's. */
function memory() {
  const limit = (file) => {
    try {
      return Number(fs.readFileSync(`/sys/fs/cgroup/${file}`, 'utf8'));
    } catch {
      return NaN;
    }
  };
  const said = [limit('memory.max'), limit('memory/memory.limit_in_bytes'), os.totalmem()];
  return Math.min(...said.filter((bytes) => bytes > 0));
}

/** Counts the body of `req`, for the function `name`, until its answer has gone and `done` is called, and answers for the
 * function once it carries more than there is room for: 503 when others hold the room, 413 when it could never fit; and
 * 408 when one that needs the room comes while the rest of this one is a long time coming, so that nobody holds it by
 * sending all but the end.
 * `most` is the bytes its project says one may carry (`maxBodySize`), in place of what fits, or undefined; `ends` when
 * its time is up, by `performance.now()`, if it has a limit. */
export function holdBody(name, req, res, most, ends) {
  // `carried` in all, `share` of it held: nothing, for a body taken as a stream.
  let [carried, share, room] = [0, 0, 0];
  let [streamed, whole, refused, closed, returned, over] = [false, false, false, false, false, false];
  // When it began to come, and when some of it last did.
  let [began, last] = [undefined, 0];
  const { socket } = req;
  let later;
  const hold = (bytes) => {
    if (over) return;
    held += bytes - share;
    large += (bytes > SMALL ? bytes : 0) - (share > SMALL ? share : 0);
    share = bytes;
    if (share) bodies.add(me);
    else bodies.delete(me);
  };
  const free = () => {
    hold(0);
    over = true;
    clearTimeout(later);
    socket?.off('close', settle);
  };
  /** Gives the room back once nobody has the body: its function has returned and its answer has gone, and no more of it
   * can come (one may answer first and read on); or it was cut off, so that its function never has the whole. Node says
   * nothing on `req` itself of a visitor who leaves after they were answered. */
  const settle = () => {
    const cut = refused ? req.destroyed : !req.complete && (req.destroyed || socket?.destroyed);
    if (cut || (closed && returned && req.complete)) free();
  };

  /** The most one body may be. */
  const one = () => most ?? (room * 7) / 8;
  /** Whether there is room for this one to hold `all`, once the bodies `without` have let go of theirs. */
  const fits = (all, without = []) => {
    let [others, othersLarge] = [held - share, large - (share > SMALL ? share : 0)];
    for (const body of without) {
      others -= body.share();
      othersLarge -= body.share() > SMALL ? body.share() : 0;
    }
    // An eighth is for small ones alone, and one its project makes room for goes once no other large one is there.
    if (all <= SMALL) return others + all <= room || others - othersLarge + all <= room / 8;
    return (others + all <= room && othersLarge + all <= (room * 7) / 8) || (othersLarge === 0 && all <= most);
  };
  /** The status to refuse `more` bytes with, or 0 once they are counted. */
  const count = (more) => {
    carried += more;
    last = performance.now();
    began ??= last;
    room ||= memory() / 4;
    if (carried > most) return 413;
    if (streamed) return 0;
    const all = share + more;
    if (all > one()) return 413;
    if (!fits(all)) {
      const behind = [...bodies].filter((body) => body !== me && body.behind());
      behind.sort((a, b) => b.share() - a.share());
      // As few as make the room, and none where all of them would not.
      const few = behind.findIndex((_, n) => fits(all, behind.slice(0, n + 1)));
      if (few < 0) return 503;
      behind.slice(0, few + 1).forEach((body) => body.giveUp());
    }
    hold(all);
    return 0;
  };

  /** Tells the function at once that the rest will not come, as Node does when a visitor leaves half way, and leaves the
   * connection to the one refused. */
  const cutOff = () => {
    req._destroy = (error, done) => {
      req.aborted = true;
      req.emit('aborted');
      process.nextTick(done, req.listenerCount('error') > 0 ? error : null);
    };
    req.destroy(Object.assign(new Error('aborted'), { code: 'ECONNRESET' }));
    setTimeout(() => req.complete || socket?.destroy(), READ_WHY_MS).unref();
  };
  const refuse = (status) => {
    refused = true;
    if (status === 413) {
      const said = `${Math.floor((one() / MB) * 10) / 10} MB`;
      console.error(`function ${name}: refused a request that carries more than ${said} (maxBodySize in platform.json says another limit)`);
      answerFor(res, 413, `This request carries more than the ${said} its function takes.\n`);
    } else if (status === 408) {
      console.error(`function ${name}: gave up on a request whose body was a long time coming, for one that needs the room`);
      answerFor(res, 408, 'The rest of this request was a long time coming, and others need the room it holds.\n');
    } else {
      console.error(`function ${name}: refused a request while others hold the memory there is for what they carry`);
      answerFor(res, 503, 'This app is taking all it can hold. Try again in a moment.\n', { 'retry-after': '5' });
    }
    cutOff();
  };

  const me = {
    share: () => share,
    /** Whether the rest of it is a long time coming. One that has come whole is its function's, however long it takes. */
    behind: () => {
      const now = performance.now();
      const slow = carried < (SLOWEST * (now - began - QUIET_MS)) / 1_000;
      return !req.complete && !refused && (slow || now - last > QUIET_MS);
    },
    giveUp: () => {
      free();
      refuse(408);
    },
  };

  const push = req.push;
  req.push = function (chunk, encoding) {
    if (!refused) {
      const status = chunk ? count(chunk.length) : 0;
      if (!status) return push.call(this, chunk, encoding);
      refuse(status);
    }
    // The rest is read and thrown away.
    return true;
  };
  const streams = () => {
    if (whole || req.readableEnded) return;
    streamed = true;
    hold(0);
  };
  const pipe = req.pipe;
  req.pipe = function (...to) {
    streams();
    return pipe.apply(this, to);
  };
  req.on('close', settle);
  socket?.on('close', settle);
  res.on('close', () => {
    closed = true;
    // Held while the function runs on for a visitor who has left, too, but not for ever by one that never returns.
    later = setTimeout(free, ends === undefined ? LEFT_MS : ends - performance.now()).unref();
    settle();
  });

  return {
    /** Whether Weft has answered in the function's place. */
    refused: () => refused,
    /** Says the function has returned. */
    done: () => {
      returned = true;
      settle();
    },
    /** `request`, whose body is `req`'s, telling whether its function reads it whole or takes it as a stream. */
    watch: (request) => {
      const body = () => (streams(), Reflect.get(Request.prototype, 'body', request));
      Object.defineProperty(request, 'body', { configurable: true, enumerable: true, get: body });
      for (const name of ['arrayBuffer', 'blob', 'bytes', 'formData', 'json', 'text']) {
        const read = request[name];
        if (typeof read !== 'function') continue;
        request[name] = () => {
          // Many look whether there is a body first: what came since is held after all.
          if (streamed) hold(carried);
          [streamed, whole] = [false, true];
          return read.call(request);
        };
      }
      return request;
    },
  };
}
