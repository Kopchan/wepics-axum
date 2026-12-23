-- Soft deletion for library sources, albums and media rows. Rows keep their
-- ids, tags and relations; active queries use `deleted_at IS NULL`.

ALTER TABLE media ADD COLUMN deleted_at TEXT;
ALTER TABLE duplica ADD COLUMN deleted_at TEXT;
ALTER TABLE albums ADD COLUMN deleted_at TEXT;
ALTER TABLE album_sources ADD COLUMN deleted_at TEXT;
ALTER TABLE media_sources ADD COLUMN deleted_at TEXT;

DROP INDEX idx_media_album_hash;
CREATE UNIQUE INDEX idx_media_album_hash_active ON media (album_id, hash)
    WHERE deleted_at IS NULL;
CREATE INDEX idx_media_album_hash ON media (album_id, hash);
CREATE INDEX idx_media_deleted_at ON media (deleted_at);
CREATE INDEX idx_duplica_deleted_at ON duplica (deleted_at);
CREATE INDEX idx_albums_deleted_at ON albums (deleted_at);
CREATE INDEX idx_album_sources_deleted_at ON album_sources (deleted_at);
CREATE INDEX idx_media_sources_deleted_at ON media_sources (deleted_at);

-- Media counters follow only active rows. Replace the old update trigger with
-- one that also handles soft-delete / restore transitions.
DROP TRIGGER media_stats_after_update;
CREATE TRIGGER media_stats_after_update
AFTER UPDATE OF album_id, "type", size, duration_sec, deleted_at ON media
FOR EACH ROW
WHEN OLD.album_id <> NEW.album_id
  OR OLD."type" <> NEW."type"
  OR OLD.size <> NEW.size
  OR OLD.duration_sec IS NOT NEW.duration_sec
  OR (OLD.deleted_at IS NULL) <> (NEW.deleted_at IS NULL)
BEGIN
    UPDATE album_stats
       SET medias_count = medias_count - 1,
           images_count = images_count - (OLD."type" IN ('image', 'vector')),
           videos_count = videos_count - (OLD."type" IN ('video', 'animated')),
           audios_count = audios_count - (OLD."type" = 'audio'),
           size         = size - OLD.size,
           duration     = duration - COALESCE(OLD.duration_sec, 0)
     WHERE album_id = OLD.album_id AND OLD.deleted_at IS NULL;

    UPDATE album_stats
       SET medias_count = medias_count + 1,
           images_count = images_count + (NEW."type" IN ('image', 'vector')),
           videos_count = videos_count + (NEW."type" IN ('video', 'animated')),
           audios_count = audios_count + (NEW."type" = 'audio'),
           size         = size + NEW.size,
           duration     = duration + COALESCE(NEW.duration_sec, 0)
     WHERE album_id = NEW.album_id AND NEW.deleted_at IS NULL;
END;

DROP TRIGGER duplica_stats_after_album_update;
CREATE TRIGGER duplica_stats_after_album_update
AFTER UPDATE OF album_id, deleted_at ON duplica
FOR EACH ROW
WHEN OLD.album_id <> NEW.album_id
  OR (OLD.deleted_at IS NULL) <> (NEW.deleted_at IS NULL)
BEGIN
    UPDATE album_stats
       SET duplica_count = duplica_count - 1
     WHERE album_id = OLD.album_id AND OLD.deleted_at IS NULL;

    UPDATE album_stats
       SET duplica_count = duplica_count + 1
     WHERE album_id = NEW.album_id AND NEW.deleted_at IS NULL;
END;

CREATE TRIGGER albums_stats_after_soft_delete
AFTER UPDATE OF deleted_at ON albums
FOR EACH ROW
WHEN (OLD.deleted_at IS NULL) <> (NEW.deleted_at IS NULL)
BEGIN
    UPDATE album_stats
       SET albums_count = albums_count +
           CASE WHEN NEW.deleted_at IS NULL THEN 1 ELSE -1 END
     WHERE album_id = NEW.parent_id;
END;

-- Hard-delete triggers only touch stats when the row was still active.
DROP TRIGGER media_stats_after_delete;
CREATE TRIGGER media_stats_after_delete
AFTER DELETE ON media
FOR EACH ROW
WHEN OLD.deleted_at IS NULL
BEGIN
    UPDATE album_stats
       SET medias_count = medias_count - 1,
           images_count = images_count - (OLD."type" IN ('image', 'vector')),
           videos_count = videos_count - (OLD."type" IN ('video', 'animated')),
           audios_count = audios_count - (OLD."type" = 'audio'),
           size         = size - OLD.size,
           duration     = duration - COALESCE(OLD.duration_sec, 0)
     WHERE album_id = OLD.album_id;
END;

DROP TRIGGER duplica_stats_after_delete;
CREATE TRIGGER duplica_stats_after_delete
AFTER DELETE ON duplica
FOR EACH ROW
WHEN OLD.deleted_at IS NULL
BEGIN
    UPDATE album_stats
       SET duplica_count = duplica_count - 1
     WHERE album_id = OLD.album_id;
END;

DROP TRIGGER albums_stats_after_delete;
CREATE TRIGGER albums_stats_after_delete
AFTER DELETE ON albums
FOR EACH ROW
WHEN OLD.deleted_at IS NULL
BEGIN
    UPDATE album_stats
       SET albums_count = albums_count - 1
     WHERE album_id = OLD.parent_id;
END;

DROP TRIGGER albums_stats_after_parent_update;
CREATE TRIGGER albums_stats_after_parent_update
AFTER UPDATE OF parent_id ON albums
FOR EACH ROW
WHEN OLD.parent_id IS NOT NEW.parent_id
BEGIN
    UPDATE album_stats
       SET albums_count = albums_count - 1
     WHERE album_id = OLD.parent_id AND OLD.deleted_at IS NULL;

    UPDATE album_stats
       SET albums_count = albums_count + 1
     WHERE album_id = NEW.parent_id AND NEW.deleted_at IS NULL;
END;
