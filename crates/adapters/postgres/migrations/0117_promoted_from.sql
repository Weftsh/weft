-- On production's build of a preview somebody promoted: that preview. Its branch's name never reaches it, for it holds
-- production's key and variables (decision 0248). A build made before this was made of none.
ALTER TABLE revisions ADD COLUMN promoted_from text;
