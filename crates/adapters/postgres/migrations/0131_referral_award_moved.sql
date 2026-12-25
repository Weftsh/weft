-- The Stripe customer a pending referral's credit moved to (decision 0198), once Stripe had the one before it no more:
-- written before that one is credited, so that every later try looks there. award_customer stays the first. Null: it
-- never moved.
ALTER TABLE referrals ADD COLUMN award_moved_to text;
