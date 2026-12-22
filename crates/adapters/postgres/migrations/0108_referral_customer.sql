-- The Stripe customer a pending referral's credit is asked for (decision 0198), written before Stripe is asked, so that a
-- later try, however long after, looks for the credit where it may have been given. Null: none has been asked for yet.
ALTER TABLE referrals ADD COLUMN award_customer text;
