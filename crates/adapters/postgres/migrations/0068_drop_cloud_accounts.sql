-- contract: 0024 copied every cloud account into `team_cloud_accounts` on 2 December 2026, and nothing has read or
-- written `cloud_accounts` since; no release was made before it. The table still holds a copy of each cloud token,
-- sealed under WEFT_SECRET_KEY, which a change of that key (decision 0176) would leave under the old key for good.
DROP TABLE IF EXISTS cloud_accounts;
