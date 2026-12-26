PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
BEGIN IMMEDIATE;
-- IDs are also capability scopes in the LAN service. Never recycle them.
CREATE TABLE IF NOT EXISTS libraries (
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
    path TEXT NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS assets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    library_id INTEGER NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
    path TEXT NOT NULL, name TEXT NOT NULL, ext TEXT NOT NULL, kind TEXT NOT NULL,
    size INTEGER NOT NULL, modified INTEGER NOT NULL, mtime_ns INTEGER NOT NULL,
    added INTEGER NOT NULL, hash TEXT NOT NULL,
    width INTEGER NOT NULL, height INTEGER NOT NULL, duration REAL NOT NULL,
    color TEXT NOT NULL, tags TEXT NOT NULL, folders TEXT NOT NULL,
    rating INTEGER NOT NULL CHECK(rating BETWEEN 0 AND 5), note TEXT NOT NULL,
    favorite INTEGER NOT NULL, trashed INTEGER NOT NULL, folder TEXT NOT NULL,
    url TEXT NOT NULL, revision INTEGER NOT NULL DEFAULT 1,
    search TEXT NOT NULL, UNIQUE(library_id, path)
);
CREATE INDEX IF NOT EXISTS by_library ON assets(library_id, trashed, added DESC, id DESC);
CREATE INDEX IF NOT EXISTS by_added ON assets(trashed, added DESC, id DESC);
CREATE INDEX IF NOT EXISTS by_kind ON assets(trashed, kind, added DESC, id DESC);
CREATE INDEX IF NOT EXISTS by_name ON assets(trashed, name COLLATE NOCASE, id);
CREATE INDEX IF NOT EXISTS by_rating ON assets(trashed, rating DESC, id DESC);
CREATE INDEX IF NOT EXISTS by_hash ON assets(trashed, hash, library_id);
CREATE TABLE IF NOT EXISTS labels (
    asset_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    category TEXT NOT NULL, value TEXT NOT NULL COLLATE NOCASE,
    PRIMARY KEY(asset_id,category,value)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS by_label ON labels(category, value, asset_id);
CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5(
    search, content='assets', content_rowid='id', tokenize='trigram'
);
CREATE TRIGGER IF NOT EXISTS insert_asset AFTER INSERT ON assets BEGIN
    INSERT INTO words(rowid,search) VALUES(new.id,new.search);
    INSERT OR IGNORE INTO labels SELECT new.id,'tag',value FROM json_each(new.tags);
    INSERT OR IGNORE INTO labels SELECT new.id,'folder',value FROM json_each(new.folders);
END;
CREATE TRIGGER IF NOT EXISTS delete_asset AFTER DELETE ON assets BEGIN
    INSERT INTO words(words,rowid,search) VALUES('delete',old.id,old.search);
END;
CREATE TRIGGER IF NOT EXISTS update_search AFTER UPDATE OF search ON assets
WHEN old.search <> new.search BEGIN
    INSERT INTO words(words,rowid,search) VALUES('delete',old.id,old.search);
    INSERT INTO words(rowid,search) VALUES(new.id,new.search);
END;
CREATE TRIGGER IF NOT EXISTS update_labels AFTER UPDATE OF tags,folders ON assets
WHEN old.tags <> new.tags OR old.folders <> new.folders BEGIN
    DELETE FROM labels WHERE asset_id = old.id;
    INSERT OR IGNORE INTO labels SELECT new.id,'tag',value FROM json_each(new.tags);
    INSERT OR IGNORE INTO labels SELECT new.id,'folder',value FROM json_each(new.folders);
END;
PRAGMA user_version = 1;
COMMIT;
