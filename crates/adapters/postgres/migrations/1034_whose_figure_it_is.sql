-- Whether the figure of the deploy that has the say over its app's memory is its own, or another came with a server since
-- (decision 1028): only its own is set aside for the app's spreads. Only added to: an older control plane names it
-- nowhere, and what that one writes counts as the deploy's own, as all did before.
ALTER TABLE placements ADD COLUMN say_own boolean NOT NULL DEFAULT true;
