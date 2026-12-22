-- An MCP client a member let in to read alone (decision 0241): the row says `read` in `agent_reach`, with none of an agent
-- token's other columns, and in `client_reads` the ids of the projects it was held to, null for every one. A control plane
-- from before this reads such a row as an agent's in part only, and refuses the token rather than take it for the member's.
ALTER TABLE api_tokens ADD COLUMN client_reads text[];
