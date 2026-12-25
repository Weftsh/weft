import assert from "node:assert/strict";
import { afterEach, mock, test } from "node:test";
import { mayBeJoined } from "./joined-zones.ts";

afterEach(() => mock.restoreAll());

/** The answer in a browser whose time zone is `timeZone`. */
function joinedIn(timeZone: string | undefined): boolean {
  mock.method(Intl, "DateTimeFormat", () => ({ resolvedOptions: () => ({ timeZone }) }));
  return mayBeJoined();
}

const UNJOINED = [
  ...["Atlantic/Canary", "Atlantic/Azores", "Atlantic/Madeira", "Atlantic/Reykjavik", "Atlantic/Jan_Mayen"],
  ...["Arctic/Longyearbyen", "Africa/Ceuta", "Asia/Nicosia", "Asia/Famagusta"],
  ...["America/Guadeloupe", "America/Martinique", "America/Cayenne", "America/Marigot", "America/St_Barthelemy"],
  ...["America/Miquelon", "Indian/Reunion", "Indian/Mayotte"],
  ...["Europe/Berlin", "Europe/London", "Europe/Zurich"],
  ...["UTC", "Etc/GMT+5", "GMT", "Eire", "+01:00", "", undefined],
];

test("leaves visitors from the EU, the EEA, the UK and Switzerland unjoined, and whoever may be from there", () => {
  for (const zone of UNJOINED) assert.equal(joinedIn(zone), false, String(zone));
});

test("leaves a visitor unjoined whose browser cannot say where it is", () => {
  mock.method(Intl, "DateTimeFormat", () => {
    throw new RangeError("no time zone");
  });
  assert.equal(mayBeJoined(), false);
});

test("joins a visitor from anywhere else", () => {
  for (const zone of ["America/New_York", "Asia/Tokyo", "Atlantic/Bermuda"]) assert.equal(joinedIn(zone), true, zone);
});
