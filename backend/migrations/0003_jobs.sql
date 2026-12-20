DROP TABLE summaries;
ALTER TABLE responses ADD COLUMN state TEXT NOT NULL DEFAULT 'queued';
ALTER TABLE responses ADD COLUMN progress INTEGER NOT NULL DEFAULT 0;
ALTER TABLE responses ADD COLUMN note TEXT NOT NULL DEFAULT '';
ALTER TABLE responses ADD COLUMN derived TEXT NOT NULL DEFAULT '{}';
CREATE INDEX response_queue ON responses(state,submitted);
CREATE TABLE exports (
    id TEXT PRIMARY KEY, form TEXT NOT NULL REFERENCES forms ON DELETE CASCADE,
    upto INTEGER NOT NULL, prompt TEXT NOT NULL, created INTEGER NOT NULL,
    state TEXT NOT NULL DEFAULT 'queued', progress INTEGER NOT NULL DEFAULT 0,
    note TEXT NOT NULL DEFAULT '', object_key TEXT, bytes INTEGER
);
CREATE UNIQUE INDEX running_export ON exports(form) WHERE state IN ('queued','running');
CREATE INDEX export_queue ON exports(state,created);
CREATE INDEX export_history ON exports(form,created DESC);
