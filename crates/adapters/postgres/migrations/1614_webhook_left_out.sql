-- When the last event was not queued for a webhook because too many deliveries waited for it (decision 0236): empty until
-- one is. Only added to: an older control plane names it nowhere, and says in its log alone that it left one out.
ALTER TABLE webhook_endpoints ADD COLUMN left_out_at bigint;
