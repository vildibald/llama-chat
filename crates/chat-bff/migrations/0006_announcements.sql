-- The role at llama-lb, as of the last login.
ALTER TABLE users ADD COLUMN is_admin INTEGER NOT NULL DEFAULT 0;

-- What admins tell all users, shown at the top of the page.
CREATE TABLE announcements (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Markdown.
    text TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('info', 'warning')),
    -- Unset: at once, and until it is deleted.
    starts_at INTEGER,
    ends_at INTEGER,
    created_at INTEGER NOT NULL,
    -- Grows with every change, and so names a version of the text.
    updated_at INTEGER NOT NULL
);

-- Who does not want to see an announcement any more. A change of it removes them.
CREATE TABLE closed_announcements (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    announcement_id INTEGER NOT NULL REFERENCES announcements (id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, announcement_id)
) WITHOUT ROWID;
CREATE INDEX closed_by_announcement ON closed_announcements (announcement_id);
