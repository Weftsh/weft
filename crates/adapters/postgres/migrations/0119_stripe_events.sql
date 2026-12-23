-- Stripe's events, each kept before its webhook is answered 2xx and until it is handled (decision 0087,
-- specs/tla/PlanStanding.tla): what happened to which of Stripe's objects, and never what the event says of it. An event
-- is of no team here: whose it is, Stripe is asked as it is handled.
CREATE TABLE stripe_events (
    id text PRIMARY KEY,
    kind text NOT NULL,
    about text NOT NULL,
    object text NOT NULL,
    subscription text,
    customer text,
    amount_paid bigint NOT NULL,
    due bigint NOT NULL,
    tries integer NOT NULL DEFAULT 0,
    lease_until bigint NOT NULL DEFAULT 0,
    handled_at bigint
);
CREATE INDEX stripe_events_due ON stripe_events (due) WHERE handled_at IS NULL;
CREATE INDEX stripe_events_handled ON stripe_events (handled_at) WHERE handled_at IS NOT NULL;
