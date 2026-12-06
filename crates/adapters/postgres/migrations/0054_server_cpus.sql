-- Each server's processors, as its agent last said (decision 0093): the autoscaler weighs its apps' CPU against them.
-- Null for a server whose agent has not said, whose CPU is then not weighed.
ALTER TABLE servers ADD COLUMN cpus integer;
