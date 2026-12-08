// What renders the pages a Gatsby site renders on request (SSR) or on its first (DSG), as Vercel's builder plugin's
// handler does (decision 0147): Gatsby's own engines, from its build's .cache, read its datastore from a copy in this
// process's /tmp, and each page and its page data are answered with the headers and status its getServerData gave.
'use strict';

const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const project = path.resolve(__dirname, '..');
let engines;

/** Gatsby's engines, started once in this process. The datastore is copied first, as Vercel's handler copies it:
 * its database writes beside what it reads, and every replica of the app reads the same build. */
function start() {
  engines ??= Promise.resolve().then(() => {
    const dbPath = fs.mkdtempSync(path.join(os.tmpdir(), 'gatsby-datastore-'));
    fs.cpSync(path.join(project, '.cache', 'data', 'datastore'), dbPath, { recursive: true });
    const { GraphQLEngine } = require(path.join(project, '.cache', 'query-engine', 'index.js'));
    const ssr = require(path.join(project, '.cache', 'page-ssr', 'index.js'));
    return { graphqlEngine: new GraphQLEngine({ dbPath }), ssr };
  });
  engines.catch(() => {
    engines = undefined;
  });
  return engines;
}

/** The page a request is for, as Vercel's handler reads it (`getPageName`): `/page-data/<page>/page-data.json` is a
 * page's data (`index` is `/`), and a page's own path is read without its `index.html` or its outer slashes. */
function pageName(url, prefix) {
  let pathName = (url.split(/[?#]/, 1)[0] || '/').slice(prefix.length);
  const isPageData = pathName.startsWith('/page-data/');
  if (isPageData) {
    pathName = pathName.split('/').slice(2, -1).join('/');
    if (pathName === 'index') pathName = '/';
  } else {
    if (path.posix.basename(pathName) === 'index.html') pathName = path.posix.dirname(pathName);
    if (pathName !== '/') pathName = pathName.replace(/(^\/|\/$)/g, '');
  }
  return { pathName, isPageData };
}

/** The ETag the `etag` package gives a string, as Vercel's handler sends with page data. */
function etag(body) {
  if (body.length === 0) return '"0-2jmj7l5rSw0yVb/vlWAYkK/YBwk"';
  const hash = crypto.createHash('sha1').update(body, 'utf8').digest('base64').substring(0, 27);
  return `"${Buffer.byteLength(body, 'utf8').toString(16)}-${hash}"`;
}

/** The handler for the pages of a site under `prefix`, called as Vercel's Node launcher calls a function, with its
 * helpers. */
exports.page = (prefix) =>
  async function gatsbyPage(req, res) {
    const { pathName, isPageData } = pageName(req.url, prefix);
    const { graphqlEngine, ssr } = await start();
    const data = await ssr.getData({ pathName, graphqlEngine, req });
    const results = isPageData ? await ssr.renderPageData({ data }) : await ssr.renderHTML({ data });
    for (const [name, value] of Object.entries(data.serverDataHeaders || {})) res.setHeader(name, value);
    if (data.serverDataStatus) res.statusCode = data.serverDataStatus;
    if (isPageData) {
      res.setHeader('ETag', etag(JSON.stringify(results)));
      res.json(results);
    } else {
      res.send(results);
    }
  };

exports.pageName = pageName;
exports.etag = etag;
