// Whether a visitor's visits may be joined to their sign-in (decision 0028): not in the EU, the EEA, the UK or
// Switzerland. The browser's time zone says where they are, so nobody's address is asked. In doubt the answer is no.

/** Zones of those countries that are not under `Europe/`. */
const UNJOINED = new Set([
  "Atlantic/Canary",
  "Atlantic/Azores",
  "Atlantic/Madeira",
  "Atlantic/Reykjavik",
  "Atlantic/Jan_Mayen",
  "Arctic/Longyearbyen",
  "Africa/Ceuta",
  "Asia/Nicosia",
  "Asia/Famagusta",
  "America/Guadeloupe",
  "America/Martinique",
  "America/Cayenne",
  "America/Marigot",
  "America/St_Barthelemy",
  "America/Miquelon",
  "Indian/Reunion",
  "Indian/Mayotte",
]);

export function mayBeJoined(): boolean {
  let zone: string | undefined;
  try {
    zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  } catch {
    // A browser that cannot say where it is.
  }
  // All of `Europe/` is left unjoined; `UTC`, `Etc/GMT+5` or `+01:00` says nothing of where somebody is.
  return !!zone?.includes("/") && !/^(Europe|Etc)\//.test(zone) && !UNJOINED.has(zone);
}
