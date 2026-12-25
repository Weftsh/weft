-- The deploy that has the say over how much memory its app has set aside (decision 0257): which one, when it was made,
-- and the figure it was handed, which may be less than `memory_mb` until it is live. All three or none: none until a
-- deploy was handed out with another figure than what was set aside. Only added to: an older control plane names none
-- of them, and its placements have none.
ALTER TABLE placements
    ADD COLUMN say_deploy text,
    ADD COLUMN say_made_at bigint,
    ADD COLUMN say_memory_mb integer;
