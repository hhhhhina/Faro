-- Faro: Transparent task scoring, estimated duration, and failure/late-completion tracking.

ALTER TABLE tasks ADD COLUMN reward_points INTEGER;
ALTER TABLE tasks ADD COLUMN estimated_minutes INTEGER;
ALTER TABLE tasks ADD COLUMN failed_at INTEGER;
ALTER TABLE tasks ADD COLUMN completion_outcome TEXT;

ALTER TABLE task_occurrences ADD COLUMN failed_at INTEGER;
ALTER TABLE task_occurrences ADD COLUMN completion_outcome TEXT;
