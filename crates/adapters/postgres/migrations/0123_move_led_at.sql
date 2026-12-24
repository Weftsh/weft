-- Since when visitors are led to the server a move goes to (decision 0071). Empty in a move that waits for it, and in one
-- that the release before this one switched: the loop's next turn writes it.
ALTER TABLE moves ADD COLUMN led_at bigint;
