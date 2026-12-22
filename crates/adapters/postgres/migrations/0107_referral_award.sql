-- When a pending referral's credit was settled (decision 0198): it is no more than the first paid invoice collected,
-- and is written before Stripe is asked, so that every try sends the same amount. Null: no invoice has been paid yet.
ALTER TABLE referrals ADD COLUMN award_set_at bigint;
