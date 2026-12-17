-- Thumbs up and down on Ask's answers (#672, decision 0090): counts per person
-- per day only, never the question or the answer.
ALTER TABLE assistant_usage ADD COLUMN thumbs_up INTEGER NOT NULL DEFAULT 0;
ALTER TABLE assistant_usage ADD COLUMN thumbs_down INTEGER NOT NULL DEFAULT 0;
