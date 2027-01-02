-- Flat folders: index nested files directly into the album with their relative
-- path in `media.name` instead of creating child albums.

ALTER TABLE album_sources
    ADD COLUMN flat INTEGER NOT NULL DEFAULT 0 CHECK (flat IN (0, 1));
