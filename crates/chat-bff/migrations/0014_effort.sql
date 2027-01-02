-- How much the chat model should think. Empty: as llama-lb has it configured for the model.
ALTER TABLE conversations ADD COLUMN effort TEXT NOT NULL DEFAULT '';
