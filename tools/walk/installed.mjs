// What the area `installs` asks of a server Weft is installed on.
import { quietly } from "./lib.mjs";

/** Asks `app` ten times a second, as its visitors do, until `over`: how often it was asked, and what each visitor it missed got. */
export function askedAllAlong(app) {
  let [asked, on] = [0, true];
  const missed = [];
  const asking = quietly(async () => {
    while (on) {
      const got = await app().catch((error) => ({ status: String(error.message ?? error) }));
      asked += 1;
      if (got.status !== 200) missed.push(got.status);
      await new Promise((yes) => setTimeout(yes, 100));
    }
  });
  return {
    async over() {
      on = false;
      await asking;
      return { asked, missed };
    },
  };
}
