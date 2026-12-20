CREATE TABLE sessions (
    digest TEXT PRIMARY KEY, subject TEXT NOT NULL, sid TEXT NOT NULL, expires INTEGER NOT NULL
);
CREATE TABLE forms (
    id TEXT PRIMARY KEY, owner TEXT NOT NULL, title TEXT NOT NULL, content TEXT NOT NULL,
    output TEXT NOT NULL, plan TEXT NOT NULL, password_hash TEXT NOT NULL,
    created INTEGER NOT NULL, active INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX by_owner ON forms(owner,created DESC);
CREATE TABLE tickets (
    digest TEXT PRIMARY KEY, form TEXT NOT NULL REFERENCES forms ON DELETE CASCADE,
    expires INTEGER NOT NULL
);
CREATE INDEX ticket_expiry ON tickets(expires);
CREATE TABLE responses (
    id TEXT PRIMARY KEY, form TEXT NOT NULL REFERENCES forms ON DELETE CASCADE,
    seq INTEGER NOT NULL, submitted INTEGER NOT NULL, answers TEXT NOT NULL,
    files TEXT NOT NULL, bytes INTEGER NOT NULL, UNIQUE(form,seq)
);
CREATE TABLE ai_config (
    id INTEGER PRIMARY KEY CHECK(id=1), provider TEXT NOT NULL, model TEXT NOT NULL,
    endpoint TEXT NOT NULL, sealed BLOB NOT NULL, revision TEXT NOT NULL
);
CREATE TABLE ai_audit (at INTEGER NOT NULL, actor TEXT NOT NULL, action TEXT NOT NULL);
CREATE TABLE summaries (
    form TEXT PRIMARY KEY REFERENCES forms ON DELETE CASCADE, count INTEGER NOT NULL,
    revision TEXT NOT NULL, text TEXT NOT NULL
);
