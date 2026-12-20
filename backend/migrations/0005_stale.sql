-- Keep the previous successful artifact available, but flag later corrections.
ALTER TABLE exports ADD COLUMN stale INTEGER NOT NULL DEFAULT 0;
