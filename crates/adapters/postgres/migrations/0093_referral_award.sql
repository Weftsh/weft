-- When a pending referral's credit was settled (decision 0198), and the Stripe customer it was settled for: the amount is
-- no more than the first paid invoice collected, and both are written before Stripe is asked, so that every try sends the
-- same. Null: no invoice has been paid yet.
ALTER TABLE referrals ADD COLUMN award_set_at bigint;
ALTER TABLE referrals ADD COLUMN award_customer text;
