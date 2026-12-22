// What Weft's hosts say for a function through Node's response, the same in each: the function host, the functions beside
// a server (`functions.mjs`), and the server host.

/** Answers for a function that has not: `status`, and `text` saying why, with no header the function set. An answer it
 * has begun is cut off, so nothing takes it for whole, and one it has ended is left to reach the visitor. What the
 * function writes afterwards goes nowhere. */
export function answerFor(res, status, text) {
  if (!res.writableEnded && res.headersSent) {
    res.destroy();
  } else if (!res.writableEnded) {
    for (const name of res.getHeaderNames()) res.removeHeader(name);
    res.writeHead(status, { 'content-type': 'text/plain; charset=utf-8' });
    res.end(text);
  }
  silence(res);
}

/** Answers for a function that failed. */
export function failed(res) {
  answerFor(res, 500, 'The function failed: its project\'s logs say why.\n');
}

/** Leaves whoever still holds `res` with a response that takes everything and does nothing. Node throws at a header set
 * on an answer already sent, and a throw in a function's own callback has nobody to catch it: it would end the process,
 * and every function in it. */
function silence(res) {
  const done = (args) => {
    const told = args.at(-1);
    if (typeof told === 'function') queueMicrotask(told);
  };
  const itself = (...args) => (done(args), res);
  const taken = (...args) => (done(args), true);
  const nothing = (...args) => done(args);
  Object.assign(res, {
    setHeader: () => res,
    setHeaders: () => res,
    appendHeader: () => res,
    writeHead: () => res,
    write: taken,
    end: itself,
    ...Object.fromEntries(
      ['removeHeader', 'flushHeaders', 'addTrailers', 'writeContinue', 'writeProcessing', 'writeEarlyHints'].map(
        (name) => [name, nothing],
      ),
    ),
  });
}
