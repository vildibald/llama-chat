-- Nobody could log in before this, so the table is empty.
DROP TABLE users;

-- Everyone who has logged in. Accounts and passwords stay in llama-lb.
CREATE TABLE users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Both together name a user of llama-lb. It never gives an id to someone else, but a name can
    -- come back with another person. The ids start again when its database is replaced.
    llama_lb_id INTEGER NOT NULL,
    username TEXT NOT NULL,
    -- The user's API key at llama-lb, encrypted with `security.secret`. llama-lb shows a key only
    -- once, when it is made.
    key_id TEXT,
    key_ciphertext BLOB,
    -- Unix milliseconds, as in every table.
    created_at INTEGER NOT NULL,
    UNIQUE (llama_lb_id, username),
    CHECK ((key_id IS NULL) = (key_ciphertext IS NULL))
);

CREATE TABLE sessions (
    -- Only a hash: whoever reads the database cannot use the sessions.
    id_sha256 BLOB PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX sessions_by_user ON sessions (user_id);
