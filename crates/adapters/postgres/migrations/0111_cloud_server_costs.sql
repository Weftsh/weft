-- What each server Weft made is: the size it was made of, and what one of that size cost a month as it was made, as its
-- provider said (decision 0073), so that a size picked since does not change what a server that runs is said to cost.
-- The servers that run are of the size their account is set to, as far as anything kept says, and cost what it says.
ALTER TABLE cloud_servers
    ADD COLUMN size text,
    ADD COLUMN price_cents bigint,
    ADD COLUMN price_currency text;
UPDATE cloud_servers AS made
SET size = COALESCE(
        NULLIF(account.size, ''),
        CASE account.provider
            WHEN 'digitalocean' THEN 's-2vcpu-4gb'
            WHEN 'hetzner' THEN 'cx22'
            WHEN 'vultr' THEN 'vc2-2c-4gb'
        END
    ),
    price_cents = account.price_cents,
    price_currency = account.price_currency
FROM team_cloud_accounts AS account
WHERE account.team = made.team AND account.provider = made.provider;
