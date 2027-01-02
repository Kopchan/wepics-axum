-- Virtual media library: real folders are sources and are attached to the
-- virtual album tree through album_sources.

CREATE TABLE media_sources (
    id         TEXT PRIMARY KEY,
    real_path  TEXT NOT NULL,
    "type"     TEXT NOT NULL DEFAULT 'folder' CHECK ("type" IN ('folder', 'file')),
    enabled    INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

-- `rel_path` is relative to the source root and uses `/` separators. Keeping
-- it relative lets Docker remap every source to `/sources/<id>` without
-- rewriting the database.
CREATE TABLE album_sources (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    album_id         INTEGER NOT NULL REFERENCES albums (id) ON DELETE CASCADE,
    source_id        TEXT    NOT NULL REFERENCES media_sources (id) ON DELETE CASCADE,
    rel_path         TEXT    NOT NULL DEFAULT '',
    mode             TEXT    NOT NULL DEFAULT 'inherit'
                             CHECK (mode IN ('inherit', 'on', 'off')),
    include_children INTEGER NOT NULL DEFAULT 1
                             CHECK (include_children IN (0, 1)),
    position         INTEGER NOT NULL DEFAULT 0,
    created_at       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_album_sources_album ON album_sources (album_id);
CREATE INDEX idx_album_sources_source ON album_sources (source_id);
CREATE UNIQUE INDEX idx_album_sources_unique ON album_sources (album_id, source_id, rel_path);

CREATE TRIGGER media_sources_touch_updated_at
AFTER UPDATE ON media_sources
FOR EACH ROW
WHEN NEW.updated_at = OLD.updated_at
BEGIN
    UPDATE media_sources
       SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
     WHERE id = NEW.id;
END;

CREATE TRIGGER album_sources_touch_updated_at
AFTER UPDATE ON album_sources
FOR EACH ROW
WHEN NEW.updated_at = OLD.updated_at
BEGIN
    UPDATE album_sources
       SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
     WHERE id = NEW.id;
END;
