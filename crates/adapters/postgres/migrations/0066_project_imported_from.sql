-- The id of the Vercel project a project was imported from, by which a vercel.json in its repository names it among
-- its related projects (decision 0167). Empty for a project made on Weft.
ALTER TABLE projects ADD COLUMN imported_from text;
