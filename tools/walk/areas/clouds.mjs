// Servers Weft makes in a cloud account, through the stand-in for the providers' APIs; and edge mode, as far as here.
import { area, check, done, equal, includes, lacks, notHere, step, until, weft } from "../lib.mjs";
import { newcomer } from "../team.mjs";

area("clouds", "Servers made in the team's own cloud account");
const TOKEN = { HCLOUD_TOKEN: "walk-hetzner-token" };
let uma;
await step("a cloud account is connected only with a token the provider takes, in a region it has", async () => {
  uma = await newcomer("cl-uma");
  await uma.weft("clouds list", { code: 0 });
  includes((await uma.weft("clouds connect hetzner --region fsn1 --max-servers 2", { env: { HCLOUD_TOKEN: "bad-token" }, code: 3 })).all, "unable to authenticate");
  includes((await uma.weft("clouds connect hetzner --region fra1 --max-servers 2", { env: TOKEN, code: 3 })).all, "fsn1");
  await uma.weft("clouds connect nowhere --region fsn1 --max-servers 2", { env: TOKEN });
  await uma.weft("clouds connect hetzner --region fsn1 --max-servers 2", { env: TOKEN, code: 0 });
  lacks((await uma.weft("--json clouds list", { code: 0 })).out, "walk-hetzner-token");
});
await step("a team with no server gets its first from the autoscaler, at its next look, and the log says why", async () => {
  const got = await until("the autoscaler to add one", async () => { const list = (await uma.weft("--json servers list", { code: 0 })).json(); return (list.servers ?? list).length === 1; }, { timeout: 60_000 });
  equal(got, true, "one server");
  await uma.weft("servers list", { code: 0 });
  includes((await uma.weft("activity", { code: 0 })).out, /autoscaler: added srv_\w+ in hetzner/);
});
await step("its scaling, limit and size are set within what the provider offers", async () => {
  await uma.weft("clouds scaling hetzner dry-run", { code: 0 });
  await uma.weft("clouds scaling hetzner sometimes", { code: 3 });
  await uma.weft("clouds sizes hetzner", { code: 0 });
  await uma.weft("clouds size hetzner cx32", { code: 0 });
  await uma.weft("clouds size hetzner enormous", { code: 3 });
  await uma.weft("clouds limit hetzner 3", { code: 0 });
  await uma.weft("clouds limit hetzner 2", { code: 0 });
  await uma.weft("clouds scaling hetzner off", { code: 0 });
  await uma.weft("clouds list", { code: 0 });
});
await step("servers are made up to the limit and no further, and what each is shows while it starts", async () => {
  await uma.weft("servers create hetzner", { code: 0 });
  await uma.weft("servers create hetzner", { code: 6 });
  await uma.weft("servers list", { code: 0 });
  await uma.weft("clouds disconnect hetzner", { code: 6 });
  await uma.weft("clouds limit hetzner 1");
});
await step("another team sees none of it", async () => {
  lacks((await weft("clouds list", { code: 0 })).out, "hetzner fsn1");
});
await step("edge mode asks for a server that could hold the address, and says so when there is none", async () => {
  await uma.weft("edge", { code: 0 });
  const refused = await uma.weft("edge enable hetzner");
  check(refused.code !== 0, "edge mode went on with servers that never started");
  await uma.weft("edge disable");
});
await step("edge mode on, its address held and handed over", async () => notHere("holding an address takes `ip route` changes on this machine, and the stand-in's servers never boot"));
await step("destroyed servers go, once, and the account can then be disconnected", async () => {
  const list = (await uma.weft("--json servers list", { code: 0 })).json();
  const made = (list.servers ?? list).filter((s) => s.id !== "srv_a");
  equal(made.length, 2, "servers made");
  for (const s of made) await uma.weft(["servers", "destroy", s.id], { code: 0 });
  await uma.weft(["servers", "destroy", made[0].id], { code: 5 });
  await uma.weft("clouds disconnect hetzner", { code: 0 });
  await uma.weft("clouds disconnect hetzner", { code: 5 });
  await uma.weft("activity", { code: 0 });
});
done();
