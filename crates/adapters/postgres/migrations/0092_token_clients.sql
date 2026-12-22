-- The MCP client a member's token was given to, by the name it gave itself (decision 0161). None for a token of
-- `weft login`'s, for an agent's, and for one made before this or by a control plane from before it.
ALTER TABLE api_tokens ADD COLUMN mcp_client text;
