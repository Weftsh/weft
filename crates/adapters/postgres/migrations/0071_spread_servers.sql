-- Spreads (decision 0178). Whether each server's agent said, when it last called, that it takes spreads: starts a
-- production's web processes for visitors alone, with none of its crons, workers or release command. Only such a
-- server is spread to. Only added to: an older control plane ignores the column, and every server reads as taking
-- none until its agent says otherwise.
ALTER TABLE servers ADD COLUMN takes_spreads boolean NOT NULL DEFAULT false;
