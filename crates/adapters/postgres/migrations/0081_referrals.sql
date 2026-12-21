-- Referral codes and attributed signups (decision 0197): each GitHub login gets one stable code; each referred
-- team is attributed at most once; a pending row becomes credited with Stripe's balance transaction id exactly once.
CREATE TABLE referral_codes (
    login text PRIMARY KEY,
    code text NOT NULL UNIQUE,
    created_at bigint NOT NULL
);

CREATE TABLE referrals (
    id text PRIMARY KEY,
    referrer_login text NOT NULL,
    referred_team text NOT NULL UNIQUE,
    referred_login text NOT NULL,
    code text NOT NULL,
    standing text NOT NULL,
    amount_cents bigint NOT NULL,
    stripe_balance_tx text,
    created_at bigint NOT NULL,
    credited_at bigint,
    CONSTRAINT referrals_standing CHECK (standing IN ('pending', 'credited')),
    CONSTRAINT referrals_credited_shape CHECK (
        (standing = 'pending' AND stripe_balance_tx IS NULL AND credited_at IS NULL)
        OR (standing = 'credited' AND stripe_balance_tx IS NOT NULL AND credited_at IS NOT NULL)
    )
);

CREATE INDEX referrals_by_referrer ON referrals (referrer_login, created_at DESC);
