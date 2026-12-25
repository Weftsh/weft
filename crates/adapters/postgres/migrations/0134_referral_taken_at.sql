-- When a pass last took a pending referral to ask Stripe whether its team has paid (decision 0198,
-- specs/tla/ReferralPass.tla): none is taken again within a day of it, whichever control plane asks. Null: never taken,
-- so it goes first.
ALTER TABLE referrals ADD COLUMN taken_at bigint;
