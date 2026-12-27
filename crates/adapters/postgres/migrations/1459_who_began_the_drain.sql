-- Who began a server's drain, a person (`drain`) or the autoscaler (`autoscaler`), written as it starts to drain and gone
-- once it takes apps again (decision 1459). Only added to: an older control plane names it nowhere, so a drain that one
-- began has none, and is told by the server's moves as before.
ALTER TABLE servers ADD COLUMN drained_by text;
