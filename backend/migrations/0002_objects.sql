-- Keys are registered before opening a writer. Committing the response removes
-- its keys from this queue in the same transaction as the new response.
CREATE TABLE garbage (
    object_key TEXT PRIMARY KEY, after INTEGER NOT NULL
);
