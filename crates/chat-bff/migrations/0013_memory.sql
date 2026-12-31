-- Whether models may note something about the user, and find earlier conversations.
ALTER TABLE users ADD COLUMN memory INTEGER NOT NULL DEFAULT TRUE;

-- What the models should know about a user in every conversation.
CREATE TABLE notes (
    -- Never used again, so that a model cannot change another note than the one it means.
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX notes_by_user ON notes (user_id, id);

-- The text of every message of users and models. Items never change. Messages have one part, rarely a
-- few. FTS5 cannot read a view with `json_each`.
CREATE VIEW said_texts AS
SELECT id, concat_ws(
    char(10), item ->> '$.content[0].text', item ->> '$.content[1].text',
    item ->> '$.content[2].text', item ->> '$.content[3].text'
) AS text
FROM items WHERE item ->> 'type' = 'message';

-- Finds messages by their words. It reads the texts from the view, and has no copy of them.
CREATE VIRTUAL TABLE said USING fts5 (
    text, content = 'said_texts', content_rowid = 'id', tokenize = 'unicode61 remove_diacritics 2'
);
INSERT INTO said (said) VALUES ('rebuild');

CREATE TRIGGER said_added AFTER INSERT ON items BEGIN
    INSERT INTO said (rowid, text) SELECT id, text FROM said_texts WHERE id = new.id;
END;
-- Before, because the index needs the old text to remove it.
CREATE TRIGGER said_removed BEFORE DELETE ON items BEGIN
    INSERT INTO said (said, rowid, text)
    SELECT 'delete', id, text FROM said_texts WHERE id = old.id;
END;
