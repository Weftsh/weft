-- Whether Weft's own lines may be taken from each server. Off for every server there is and every new one, until its
-- team switches it on. Only added to: an older control plane does not name it, and leaves it as it is.
ALTER TABLE servers ADD COLUMN sends_lines boolean NOT NULL DEFAULT false;
