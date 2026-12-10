-- Which of the control plane's secret keys each server last called in with, and which each revision's app was given
-- (decision 0176), as the key's short id. Null for a server or revision from before keys were recorded: a rotation
-- counts it as still to reach.
ALTER TABLE servers ADD COLUMN keyed text;
ALTER TABLE revisions ADD COLUMN app_key text;
