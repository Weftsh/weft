-- What one server Weft makes in an account costs a month, as the provider said when the account was connected or its
-- limit last changed (decision 0073). Empty when it did not say, and for accounts connected before.
ALTER TABLE team_cloud_accounts ADD COLUMN price_cents bigint;
ALTER TABLE team_cloud_accounts ADD COLUMN price_currency text;
