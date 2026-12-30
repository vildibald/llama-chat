-- What a model reads of a document that the user has attached. NULL for all other files.
ALTER TABLE files ADD COLUMN text TEXT;
