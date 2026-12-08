// Weft's part in a Gatsby build (decision 0147), which gatsby-node's onPostBuild calls as the build ends, where Weft
// puts it as Vercel puts its builder plugin (@vercel/gatsby-plugin-vercel-builder). It writes what that plugin writes in
// .vercel/output: Gatsby's files, linked from `public` under its path prefix; a function for each Gatsby Function, and
// for each page Gatsby renders on request (SSR) or on its first (DSG), with its page data; and config.json. What Weft
// makes the routes from as Vercel's routing does (Gatsby's redirects, its trailing slash and its path prefix) goes in
// .weft/gatsby.json.
'use strict';

const fs = require('node:fs');
const path = require('node:path');

const OUTPUT = path.join('.vercel', 'output');
const FUNCTIONS = path.join(OUTPUT, 'functions');
const SSR = path.join('.weft', 'gatsby-ssr.cjs');

exports.onPostBuild = async ({ store }) => {
  const state = store.getState();
  if (!(state.pages instanceof Map) || !Array.isArray(state.redirects)) {
    console.log('Weft: Gatsby left no pages or redirects it could read, so its public folder is served as it is');
    return;
  }
  console.log('Creating the build output Vercel creates for Gatsby');
  const config = state.config || {};
  const prefix = config.pathPrefix || '';
  const rendered = Array.from(state.pages.values()).filter((page) => page.mode === 'SSR' || page.mode === 'DSG');
  for (const fn of state.functions || []) {
    // As Vercel's plugin: a function it cannot write is left out, and the build goes on.
    try {
      gatsbyFunction(fn, prefix);
    } catch (error) {
      console.error(`Weft: could not write the Gatsby Function ${fn.functionRoute}: ${error.message}`);
    }
  }
  rendered.forEach((page, index) => renderedPage(page, index, prefix));
  linkTree('public', path.join(OUTPUT, 'static', prefix));
  fs.writeFileSync(path.join(OUTPUT, 'config.json'), JSON.stringify({ version: 3 }));
  const redirects = state.redirects.map(({ fromPath, toPath, isPermanent, statusCode }) => ({
    fromPath,
    toPath,
    isPermanent,
    statusCode,
  }));
  const routing = { trailingSlash: config.trailingSlash, pathPrefix: prefix, redirects };
  fs.mkdirSync('.weft', { recursive: true });
  fs.writeFileSync(path.join('.weft', 'gatsby.json'), JSON.stringify(routing));
};

/** `public` linked into `to`, as Vercel's `hardLinkDir` does: each file linked (copied where it cannot be), none of
 * `node_modules`. A link is linked as itself, never followed. */
function linkTree(from, to) {
  fs.mkdirSync(to, { recursive: true });
  for (const name of fs.readdirSync(from)) {
    if (name === 'node_modules') continue;
    const [source, target] = [path.join(from, name), path.join(to, name)];
    if (fs.lstatSync(source).isDirectory()) {
      linkTree(source, target);
      continue;
    }
    fs.rmSync(target, { force: true });
    try {
      fs.linkSync(source, target);
    } catch {
      fs.copyFileSync(source, target);
    }
  }
}

/** A function folder at `name` (under .vercel/output/functions) whose `index.cjs` is `code`, run as Vercel runs a Node
 * function, with its helpers. */
function writeFunction(name, code) {
  const dir = path.join(FUNCTIONS, `${name}.func`);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, 'index.cjs'), code);
  const runtime = `nodejs${process.versions.node.split('.')[0]}.x`;
  const vc = { runtime, handler: 'index.cjs', launcherType: 'Nodejs', shouldAddHelpers: true };
  fs.writeFileSync(path.join(dir, '.vc-config.json'), JSON.stringify(vc));
  return dir;
}

/** What `dir`'s `index.cjs` requires to reach `file`, in the project. */
function from(dir, file) {
  const relative = path.relative(dir, path.resolve(file)).split(path.sep).join('/');
  return JSON.stringify(relative.startsWith('.') ? relative : `./${relative}`);
}

/** A Gatsby Function, at `api/<prefix>/<route>` as Vercel's plugin puts it: the code Gatsby compiled for it, called as
 * Vercel's Node launcher calls it, with a request and a response. */
function gatsbyFunction(fn, prefix) {
  const compiled = fn.absoluteCompiledFilePath || path.join('.cache', 'functions', fn.relativeCompiledFilePath);
  const name = path.join('api', prefix, fn.functionRoute);
  const dir = path.join(FUNCTIONS, `${name}.func`);
  writeFunction(
    name,
    `// Written by Weft: the Gatsby Function ${JSON.stringify(fn.originalRelativeFilePath || fn.functionRoute)}.\n` +
      `const compiled = require(${from(dir, compiled)});\n` +
      `const handler = typeof compiled === 'function' ? compiled : compiled.default ?? compiled;\n` +
      `module.exports = function gatsbyFunction(req, res) {\n  return handler(req, res);\n};\n`,
  );
}

/** A page Gatsby renders on request, at its `index.html` and its page data, as Vercel's plugin puts it; a DSG page's
 * function says, as Vercel's does, how long what it rendered may be kept. */
function renderedPage(page, index, prefix) {
  const pageData = path.join(prefix, 'page-data', !page.path || page.path === '/' ? 'index' : page.path, 'page-data.json');
  for (const name of [path.join(prefix, page.path, 'index.html'), pageData]) {
    const dir = path.join(FUNCTIONS, `${name}.func`);
    writeFunction(name, `module.exports = require(${from(dir, SSR)}).page(${JSON.stringify(prefix)});\n`);
    if (page.mode === 'DSG') {
      const kept = { group: index + 1, expiration: 600 };
      fs.writeFileSync(path.join(FUNCTIONS, `${name}.prerender-config.json`), JSON.stringify(kept));
    }
  }
}
