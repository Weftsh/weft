-- The size of the servers Weft makes in a cloud account, as the provider names it, when the team picked one. Empty
-- for the size Weft picks (2 vCPUs and about 4 GB), which every account connected before sizes could be picked has.
ALTER TABLE team_cloud_accounts ADD COLUMN size text;
