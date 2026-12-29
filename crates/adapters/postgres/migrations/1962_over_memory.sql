-- That an app went over its memory, as its server last said: when it last did (milliseconds since the Unix epoch), the
-- limit it had then, and how often in the 24 hours before. All three or none: none for an app that did not, and for one
-- an agent from before this said.
ALTER TABLE app_states ADD COLUMN over_memory_last bigint;
ALTER TABLE app_states ADD COLUMN over_memory_limit_mb bigint;
ALTER TABLE app_states ADD COLUMN over_memory_times bigint;
