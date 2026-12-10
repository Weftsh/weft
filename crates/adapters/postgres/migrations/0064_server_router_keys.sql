-- The public half of each server's router key, as its agent last said (decision 0167): the team's other routers pin it
-- in the channel that carries calls between their apps. Null for a server whose agent has not said.
ALTER TABLE servers ADD COLUMN router_key text;
