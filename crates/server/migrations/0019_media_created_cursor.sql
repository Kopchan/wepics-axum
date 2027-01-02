-- Creation-order pagination and new-media detection use (created_at, id).
CREATE INDEX IF NOT EXISTS idx_media_album_created_at
    ON media (album_id, created_at, id);
CREATE INDEX IF NOT EXISTS idx_media_created_at
    ON media (created_at, id);
