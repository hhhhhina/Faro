-- DidaLike M4: device-local snooze counter for 2nd-reminder strong escalation.

ALTER TABLE reminder_fires ADD COLUMN snooze_count INTEGER NOT NULL DEFAULT 0;
