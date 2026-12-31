-- The tools of the user's computers run without asking (YOLO mode).
ALTER TABLE users ADD COLUMN run_without_asking INTEGER NOT NULL DEFAULT FALSE;

-- The computers of users, whose MCP servers only their owner gets.
CREATE TABLE computers (
    -- Never used again, so that a permission cannot end up at another one.
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    -- Only a hash: whoever reads the database cannot pretend to be the computer.
    token_sha256 BLOB NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    -- When it was connected the last time.
    seen_at INTEGER,
    UNIQUE (user_id, name)
);

-- What a computer proves with that it belongs to a user. Each works once.
CREATE TABLE pairing_codes (
    user_id INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    code_sha256 BLOB NOT NULL UNIQUE,
    expires_at INTEGER NOT NULL
);

-- The tools that the user always allows.
CREATE TABLE allowed_tools (
    computer_id INTEGER NOT NULL REFERENCES computers (id) ON DELETE CASCADE,
    tool TEXT NOT NULL,
    -- Of its description and arguments. A tool that has changed needs a new permission.
    definition_sha256 BLOB NOT NULL,
    PRIMARY KEY (computer_id, tool)
) WITHOUT ROWID;
