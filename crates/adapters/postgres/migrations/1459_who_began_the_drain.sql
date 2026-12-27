-- Who began a server's drain, a person (`drain`) or the autoscaler (`autoscaler`), written as it starts to drain and gone
-- once it takes apps again (decision 1459). Only added to: an older control plane names it nowhere, so a drain that one
-- began has none, and is told by the server's moves as before.
ALTER TABLE servers ADD COLUMN drained_by text;

-- An older control plane, run beside this one or after a rollback, ends a drain and leaves who began it. Its next drain
-- would then go on as theirs. So the row forgets it by itself, whoever ends the drain.
CREATE FUNCTION forget_who_drained() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.drained_by := NULL;
    RETURN NEW;
END
$$;
CREATE TRIGGER forget_who_drained BEFORE UPDATE OF standing ON servers
    FOR EACH ROW WHEN (NEW.standing <> 'draining') EXECUTE FUNCTION forget_who_drained();
