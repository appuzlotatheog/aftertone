CREATE TABLE online_history (
    provider TEXT NOT NULL,
    source_id TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    artwork TEXT,
    duration REAL NOT NULL,
    played INTEGER NOT NULL,
    PRIMARY KEY(provider,source_id)
);
PRAGMA user_version = 3;
