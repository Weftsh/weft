-- What a server said of its apps and of its patch state goes as the server is removed (decision 0212). This forgets what
-- servers removed before that left, and any word kept for a team whose server it is not. A release before this one that
-- removes a server while the two run leaves its words, which nobody is shown.
DELETE FROM app_state_words AS words USING servers
    WHERE servers.id = words.server AND (servers.standing = 'retired' OR servers.team <> words.team);
DELETE FROM server_hygiene AS words USING servers
    WHERE servers.id = words.server AND (servers.standing = 'retired' OR servers.team <> words.team);
