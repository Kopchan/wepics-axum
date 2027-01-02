-- Age ratings as entities, matching the legacy MySQL `wepics.age_ratings`.
--
-- The old server kept a row per rating (G, PG12, R15, R18, R18G) and pointed
-- albums and images at it. SQLite used to store only the numeric level, which
-- is enough for sorting and display but loses the code, colour and preset.
-- The FK columns keep the entity relation; `rating_level` stays as the cached
-- level that the read API and filters already expose.

CREATE TABLE age_ratings (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code        TEXT    NOT NULL UNIQUE,
    name        TEXT    NOT NULL UNIQUE,
    description TEXT,
    color       TEXT,
    level       INTEGER NOT NULL DEFAULT 0,
    preset      TEXT    NOT NULL DEFAULT 'show'
                        CHECK (preset IN ('show', 'blur', 'hide')),
    created_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at  TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_age_ratings_level ON age_ratings (level);

ALTER TABLE albums ADD COLUMN age_rating_id INTEGER
    REFERENCES age_ratings (id) ON DELETE SET NULL;
ALTER TABLE media ADD COLUMN age_rating_id INTEGER
    REFERENCES age_ratings (id) ON DELETE SET NULL;

CREATE INDEX idx_albums_age_rating_id ON albums (age_rating_id);
CREATE INDEX idx_media_age_rating_id ON media (age_rating_id);

-- Keep `updated_at` honest for raw UPDATEs, like the other tables.
CREATE TRIGGER age_ratings_touch_updated_at
AFTER UPDATE ON age_ratings
FOR EACH ROW
WHEN NEW.updated_at = OLD.updated_at
BEGIN
    UPDATE age_ratings
       SET updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
     WHERE id = NEW.id;
END;