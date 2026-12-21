// Alerts by email on the wire (decision 0100). Kept apart from `types.ts` so each file holds one part of the API.

/** `AlertAddressView`: one address of `weft alerts`. */
export interface AlertAddressView {
  readonly address: string;
  readonly added_at: number;
  /** When someone confirmed it from the link mailed to it; absent while it waits, and gets nothing. */
  readonly confirmed_at?: number;
}

/** `AlertAddressAdded`: what `weft alerts add` did: `confirmed` when it was already, else a link was mailed. */
export interface AlertAddressAdded {
  readonly address: string;
  readonly confirmed: boolean;
}

/** `AlertAddressRemoved`: what `weft alerts remove` did. */
export interface AlertAddressRemoved {
  readonly address: string;
  readonly removed: boolean;
}

/** `AlertSettingsView`: team defaults for production uptime mail (decision 0197). */
export interface AlertSettingsView {
  /** Continuous downtime before a production-down mail, in seconds (default 300). */
  readonly downtime_alert_delay_seconds: number;
  /** Whether deploys and promotions pause uptime mail (default true). */
  readonly pause_alerts_during_deploy: boolean;
}
