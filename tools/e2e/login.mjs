// Signs anyone in on the running test stack with its own `weft login`, and no browser: the walk's `Person` goes through
// the pages, GitHub's stand-in twice among them.
//
//   node tools/e2e/login.mjs <login>
//
// It prints one line, the folder to give `weft` as WEFT_CONFIG_DIR, and the token in it nowhere. After env.sh the
// operator's WEFT_TOKEN wins over that folder, and an empty one is read as a token too, so it is taken out:
//
//   mona=$(node tools/e2e/login.mjs mona) && env -u WEFT_TOKEN WEFT_CONFIG_DIR=$mona $W whoami
//
// WEFT_E2E and WEFT_E2E_PROFILE are what the stack was started with. It ends with 1 when they may not sign in, after what
// the CLI said, and with 2 when it was not asked rightly or no stack answers.
import { accessSync, constants } from "node:fs";
import { ask, CP, PATIENCE, quietly, TREE } from "../walk/lib.mjs";
import { GITHUB, Person } from "../walk/team.mjs";

const WITHIN_MS = 3_000;
const [login, ...more] = process.argv.slice(2);
const profile = process.env.WEFT_E2E_PROFILE || "debug";
const program = `${TREE}/target/${profile}/weft`;

const stop = (code, said) => {
  console.error(said);
  process.exit(code);
};

/** Ends unless `url` answers in time, with `status` where one is given. */
const answers = async (url, status) => {
  // `ask` waits as many times longer as the walk's machine is slower.
  const answer = await quietly(() => ask(url, { timeout: WITHIN_MS / PATIENCE })).catch((error) => ({ error }));
  if (answer.error || (status && answer.status !== status)) {
    const why = answer.error ? answer.error.message || answer.error.code : `it said ${answer.status}`;
    stop(2, `no stack answers at ${url}: ${why}. Next: bash tools/factory/stack.sh up, or tools/e2e/up.sh`);
  }
};

// A login as the stand-in takes it (tools/e2e/github.mjs): it names a folder too.
if (more.length > 0 || !/^[A-Za-z0-9][A-Za-z0-9-]{0,38}$/.test(login ?? "")) {
  stop(2, "node tools/e2e/login.mjs <login>, a GitHub login such as mona: the stand-in takes any");
}
try {
  accessSync(program, constants.X_OK);
} catch {
  stop(2, `there is no program ${program}. Next: cargo build -p weft-cli, or WEFT_E2E_PROFILE as the stack was started with`);
}
await Promise.all([answers(`${CP}/healthz`, 200), answers(`${GITHUB}/`)]);

try {
  const signed = await new Person(login).login_({ program });
  if (!signed.token) stop(1, signed.out);
  console.log(signed.config);
} catch (error) {
  stop(1, `${login} is not signed in: ${error.message}`);
}
