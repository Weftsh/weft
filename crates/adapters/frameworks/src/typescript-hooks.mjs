// TypeScript for Weft's hosts (decisions 0133, 0135): on Node, a TypeScript file and what it imports are compiled
// with the project's own `typescript` when it has one, and otherwise run with Node's type stripping; a relative import
// with no extension, or `.js` for a `.ts` file, finds the file that is there, as a bundler would. Bun runs TypeScript
// itself, and a Node too old for module hooks is left as it is.
import fs from 'node:fs';
import * as modules from 'node:module';
import { fileURLToPath } from 'node:url';

const typescript = /\.[cm]?tsx?$/;
/** Set once the hooks are in place: a server and the functions beside it share a process, and ask for them once each. */
let registered = false;

/** Relative imports found as a bundler finds them, and TypeScript compiled by the project's own compiler, which is
 * looked for from `from`, a file in the project. */
export function typescriptHooks(from) {
  if (registered || globalThis.Bun || typeof modules.registerHooks !== 'function') return;
  registered = true;
  let compiler;
  try {
    compiler = modules.createRequire(from)('typescript');
  } catch {
    compiler = null; // Node strips the types itself.
  }
  const tried = (specifier, base) => {
    const bare = specifier.replace(/\.[cm]?js$/, '');
    const names = [specifier, `${bare}.ts`, `${bare}.tsx`, `${bare}.mts`, `${bare}.cts`, `${specifier}.js`, `${specifier}.mjs`];
    for (const index of ['index.ts', 'index.tsx', 'index.js', 'index.mjs']) names.push(`${specifier}/${index}`);
    return names.map((name) => new URL(name, base)).find((url) => fs.statSync(url, { throwIfNoEntry: false })?.isFile());
  };
  modules.registerHooks({
    resolve(specifier, context, next) {
      try {
        return next(specifier, context);
      } catch (error) {
        const relative = specifier.startsWith('./') || specifier.startsWith('../');
        const found = relative && context.parentURL?.startsWith('file:') && tried(specifier, context.parentURL);
        if (!found) throw error;
        return next(found.href, context);
      }
    },
    load(url, context, next) {
      if (!compiler || !url.startsWith('file:') || !typescript.test(url) || url.includes('/node_modules/')) {
        return next(url, context);
      }
      const file = fileURLToPath(url);
      const source = fs.readFileSync(file, 'utf8');
      const commonjs = file.endsWith('.cts') || (!file.endsWith('.mts') && !/^\s*(import|export)\s/m.test(source));
      const { outputText } = compiler.transpileModule(source, {
        fileName: file,
        compilerOptions: {
          module: commonjs ? compiler.ModuleKind.CommonJS : compiler.ModuleKind.ESNext,
          target: compiler.ScriptTarget.ES2022,
          jsx: compiler.JsxEmit.ReactJSX,
          experimentalDecorators: true,
          emitDecoratorMetadata: true,
          esModuleInterop: true,
          sourceMap: false,
        },
      });
      return { format: commonjs ? 'commonjs' : 'module', source: outputText, shortCircuit: true };
    },
  });
}
