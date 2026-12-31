-- The models that admins prefer for the tools for pictures and videos, in the only row. Empty: none.
CREATE TABLE preferred_models (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    make_image TEXT NOT NULL DEFAULT '',
    edit_image TEXT NOT NULL DEFAULT '',
    make_video TEXT NOT NULL DEFAULT ''
);
INSERT INTO preferred_models (id) VALUES (1);
