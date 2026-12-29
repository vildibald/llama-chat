-- The pictures of the editor. They do not belong to a conversation.
CREATE TABLE pictures (
    id TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    -- When the last version was saved.
    updated_at INTEGER NOT NULL
);
CREATE INDEX pictures_by_user ON pictures (user_id, updated_at);

-- The first one is what the user began with.
CREATE TABLE picture_versions (
    -- Never used again, because browsers may keep the content.
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    picture_id TEXT NOT NULL REFERENCES pictures (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    -- A PNG, JPEG or WebP, which its beginning tells.
    content BLOB NOT NULL
);
CREATE INDEX picture_versions_by_picture ON picture_versions (picture_id);
