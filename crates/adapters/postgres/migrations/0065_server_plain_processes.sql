-- Whether each server's agent said, when it last called, that it runs apps as plain processes (decision 0167): in no
-- container and no network of their own, so no private network reaches them. False for an agent that has not said.
ALTER TABLE servers ADD COLUMN plain_processes boolean NOT NULL DEFAULT false;
