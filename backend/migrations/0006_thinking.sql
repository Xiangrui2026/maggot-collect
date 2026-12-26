ALTER TABLE ai_config ADD COLUMN thinking TEXT
 CHECK (thinking IS NULL OR thinking IN ('default','off','low','medium','high'));
