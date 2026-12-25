# 104. pnpm from 12

The conformance corpus (decision 0131) found every build on pnpm 12, the registry's latest, failing: "Could not download
the pnpm 12.26.0 binary: EROFS: read-only file system". pnpm from 12 is a program per kind of server, in a package of its
own that pnpm's install script puts in place of the `pnpm` package's placeholders; Weft runs no package's scripts, so
the placeholders tried to download it into the toolchain's folder, which a build's container mounts read-only. The
agent now fetches that package itself (decision 0090). acme/pnpm12 asks for Node `22.x` and `pnpm@12.26.0`; its build
writes what it ran on, and its server answers with that and what `pnpm --version` and `pn --version` say.

```sh
$W projects create pnpm12 --repo acme/pnpm12 && $W deploy pnpm12 && ready pnpm12
$W logs pnpm12 | grep -E 'pnpm 12|Done in'   # pnpm 12.26.0, fetched from registry.npmjs.org; Done in 14ms using pnpm v12.26.0
r pnpm12.weft.localhost /    # built on v22.23.5 with pnpm/12.26.0 ...; running on v22.23.5, pnpm 12.26.0, pn 12.26.0
$W run pnpm12 "pnpm --version && pnpx --version"   # 12.26.0, 12.26.0
```

In `data-a/toolchains/pnpm/12.26.0`, `package/pnpm`, `pn`, `pnpx` and `pnx` are one file with
`package/node_modules/@pnpm/exe.linux-x64/pnpm` (one inode, five links), a 61 MB x86-64 ELF executable. Then the
folder was made as a server kept it before: `package/node_modules` removed and the four programs replaced with
placeholders that fail. The next deploy's log said "pnpm 12.26.0, fetched from registry.npmjs.org", not "kept on this
server", and the build passed; the deploy after it said "kept on this server". Last run 8 December 2026.

## Last run

- Date: 2026-12-08
- Flow: pnpm from 12 (decision 0090): acme/pnpm12, `packageManager: pnpm@12.26.0`, built in runc on pnpm 12.26.0 fetched from the npm registry with its program for the server, `@pnpm/exe.linux-x64`, put in place of the package's four placeholders; `pnpm install`, the build, the app's own `pnpm --version` and `pn --version`, and `weft run`'s `pnpx --version` all on 12.26.0; a pnpm kept without its program, as a server kept one before, fetched again on the next deploy, and kept after
- Result: Pass
