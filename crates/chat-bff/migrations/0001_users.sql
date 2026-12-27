-- Everyone who has logged in. Accounts and passwords stay in llama-lb, whose login names a user by
-- the username only.
CREATE TABLE users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    -- The user's API key at llama-lb, encrypted with `security.secret`. llama-lb shows a key only
    -- once, when it is made.
    key_id TEXT,
    key_ciphertext BLOB,
    -- Unix milliseconds, as in every table.
    created_at INTEGER NOT NULL,
    CHECK ((key_id IS NULL) = (key_ciphertext IS NULL))
);
