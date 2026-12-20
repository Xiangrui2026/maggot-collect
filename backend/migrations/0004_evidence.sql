-- Preserve partial answers and the reasons for requesting a review.
ALTER TABLE responses ADD COLUMN evidence TEXT NOT NULL DEFAULT '{}';
ALTER TABLE exports ADD COLUMN snapshot TEXT;
