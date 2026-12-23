-- Allow historical soft-deleted rows to share a file name with a new active
-- row. Only active rows must be unique by name.
DROP INDEX idx_media_album_name;
CREATE UNIQUE INDEX idx_media_album_name_active ON media (album_id, name)
    WHERE deleted_at IS NULL;
CREATE INDEX idx_media_album_name ON media (album_id, name);
CREATE INDEX idx_media_album_name_hash ON media (album_id, name, hash);

DROP INDEX idx_duplica_album_name;
CREATE UNIQUE INDEX idx_duplica_album_name_active ON duplica (album_id, name)
    WHERE deleted_at IS NULL;
CREATE INDEX idx_duplica_album_name ON duplica (album_id, name);
