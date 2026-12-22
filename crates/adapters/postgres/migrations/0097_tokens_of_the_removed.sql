-- Removing a member forgets their tokens for the team, in the same step (decision 0013, amended). Those of people
-- removed before then work for nobody, and would again the day their login is added back: they go too.
DELETE FROM api_tokens
WHERE login IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM members WHERE members.team = api_tokens.team AND members.login = api_tokens.login);
