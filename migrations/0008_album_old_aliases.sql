-- Indexed lookup table for `albums.old_aliases`.
--
-- `old_aliases` stays the JSON array exposed to clients; this table mirrors it
-- so routing by a legacy alias or former hash is a lookup by primary key
-- instead of scanning and parsing JSON on every album request.

CREATE TABLE album_old_aliases (
    alias    TEXT    NOT NULL PRIMARY KEY,
    album_id INTEGER NOT NULL REFERENCES albums (id) ON DELETE CASCADE
) WITHOUT ROWID;

CREATE INDEX idx_album_old_aliases_album_id ON album_old_aliases (album_id);

-- Backfill existing JSON arrays.
INSERT OR IGNORE INTO album_old_aliases (alias, album_id)
SELECT json_each.value, albums.id
FROM albums, json_each(
    CASE
        WHEN json_valid(albums.old_aliases)
         AND json_type(albums.old_aliases) = 'array'
        THEN albums.old_aliases
        ELSE '[]'
    END
)
WHERE json_each.type = 'text' AND json_each.value <> '';

-- Keep the lookup table in sync whenever `albums.old_aliases` is written.
CREATE TRIGGER albums_old_aliases_after_insert
AFTER INSERT ON albums
FOR EACH ROW
BEGIN
    INSERT OR IGNORE INTO album_old_aliases (alias, album_id)
    SELECT json_each.value, NEW.id
    FROM json_each(
        CASE
            WHEN json_valid(NEW.old_aliases)
             AND json_type(NEW.old_aliases) = 'array'
            THEN NEW.old_aliases
            ELSE '[]'
        END
    )
    WHERE json_each.type = 'text' AND json_each.value <> '';
END;

CREATE TRIGGER albums_old_aliases_after_update
AFTER UPDATE OF old_aliases ON albums
FOR EACH ROW
BEGIN
    DELETE FROM album_old_aliases WHERE album_id = NEW.id;
    INSERT OR IGNORE INTO album_old_aliases (alias, album_id)
    SELECT json_each.value, NEW.id
    FROM json_each(
        CASE
            WHEN json_valid(NEW.old_aliases)
             AND json_type(NEW.old_aliases) = 'array'
            THEN NEW.old_aliases
            ELSE '[]'
        END
    )
    WHERE json_each.type = 'text' AND json_each.value <> '';
END;

CREATE TRIGGER albums_old_aliases_after_delete
AFTER DELETE ON albums
FOR EACH ROW
BEGIN
    DELETE FROM album_old_aliases WHERE album_id = OLD.id;
END;
