-- JSON, the names of the skills that the user wants in every answer.
ALTER TABLE conversations ADD COLUMN skills TEXT NOT NULL DEFAULT '[]';
