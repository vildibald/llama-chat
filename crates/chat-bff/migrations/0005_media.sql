-- Pictures that the user has sent stay when the answer is replaced.
ALTER TABLE files ADD COLUMN uploaded INTEGER NOT NULL DEFAULT 0;

-- Videos are made for minutes, also while no page is open and after a restart.
CREATE TABLE videos (
    id TEXT PRIMARY KEY,
    -- The message of the user that the video is made for.
    message_id INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    llama_lb_id TEXT NOT NULL,
    model TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'done', 'failed')),
    -- In percent, if the engine tells it.
    progress INTEGER,
    -- Why there is no video: a code, and the reason of the engine.
    error TEXT,
    message TEXT,
    file_id TEXT REFERENCES files (id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX videos_by_message ON videos (message_id);
CREATE INDEX videos_by_file ON videos (file_id);
