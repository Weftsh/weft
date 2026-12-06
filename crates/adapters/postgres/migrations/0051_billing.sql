-- Each team's billing on the hosted plan (decision 0087): its customer, subscription and item at Stripe, the standing
-- Stripe last said, the quantity the subscription was last set to, when its period ends and whether it ends then,
-- and the checkout session it was last sent to. A team with no row has nothing at Stripe.
CREATE TABLE billing (
    team text PRIMARY KEY,
    customer text,
    subscription text,
    item text,
    standing text NOT NULL,
    quantity bigint NOT NULL,
    period_end bigint,
    ends_at_period_end boolean NOT NULL,
    checkout text
);
