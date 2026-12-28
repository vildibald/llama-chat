-- JSON, the names of the servers and tools that the user has switched off.
ALTER TABLE conversations ADD COLUMN tools_off TEXT NOT NULL DEFAULT '[]';

-- What tools have returned besides text.
CREATE TABLE files (
    id TEXT PRIMARY KEY,
    -- The message of the user during whose answer the file was made.
    message_id INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    content BLOB NOT NULL
);
CREATE INDEX files_by_message ON files (message_id);
