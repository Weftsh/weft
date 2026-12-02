-- What each server takes (decision 0024): its labels, comma separated; NULL for every label, which is what
-- every server known so far takes. Only added to.
ALTER TABLE servers ADD COLUMN labels text;
