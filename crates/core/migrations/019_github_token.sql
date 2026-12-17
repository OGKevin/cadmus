CREATE TABLE github_token (
    id    INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
    token BLOB NOT NULL CHECK (length(token) > 0)
) STRICT;
