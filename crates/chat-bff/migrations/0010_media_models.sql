-- The models that the tools for pictures and videos should use. Empty: the chat model chooses.
ALTER TABLE conversations ADD COLUMN image_model TEXT NOT NULL DEFAULT '';
ALTER TABLE conversations ADD COLUMN video_model TEXT NOT NULL DEFAULT '';
