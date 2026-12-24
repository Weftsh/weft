// Generated from weft_contracts::secrets::HANDS_OUT: do not edit. After changing it, run
// `WEFT_WRITE=1 cargo nextest run -p weft-contracts typescript` (a test fails until you do).

/** The operations that hand out a secret: a browser keeps no answer of theirs (decision 0263). */
export const HANDS_OUT = [
  "env.pull",
  "env.export",
  "servers.install_script",
] as const;
