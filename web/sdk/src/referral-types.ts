// Referral codes on the wire (decision 0198). Kept apart from `types.ts` so each file holds one part of the API.

/** `ReferralView`: the person's link and counts, as `weft referrals` and the Referrals tab show. */
export interface ReferralView {
  readonly code: string;
  /** `https://weft.sh/r/<code>`. */
  readonly link: string;
  readonly signed_up: number;
  readonly converted: number;
  readonly free_months: number;
  /** The credit earned, in cents: what each converted referral first paid, up to one month at the plan's base price. */
  readonly earned_cents: number;
}
