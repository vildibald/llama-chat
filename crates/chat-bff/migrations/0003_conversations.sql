CREATE TABLE conversations (
    id TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- Empty until the user or the first message sets one.
    title TEXT NOT NULL,
    model TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    -- The last message. Another title or model does not count.
    updated_at INTEGER NOT NULL
);
CREATE INDEX conversations_by_activity ON conversations (user_id, updated_at DESC, id DESC);

-- What was said, by the user, the model and its tools.
CREATE TABLE items (
    -- Also the order in the conversation.
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id TEXT NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
    -- JSON, an input item of the Responses API.
    item TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX items_by_conversation ON items (conversation_id, id);
