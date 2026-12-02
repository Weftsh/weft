-- Tokens for agents (decision 0030): a name, one project, previews or production, and the day they stop. A
-- personal token has none of them. An agent token made with the operator's token belongs to no login. Only
-- added to and loosened, so a control plane one release behind still reads every row it wrote.
ALTER TABLE api_tokens ALTER COLUMN login DROP NOT NULL;
ALTER TABLE api_tokens ADD COLUMN agent_name text;
ALTER TABLE api_tokens ADD COLUMN agent_project text;
ALTER TABLE api_tokens ADD COLUMN agent_reach text;
ALTER TABLE api_tokens ADD COLUMN expires_at bigint;
