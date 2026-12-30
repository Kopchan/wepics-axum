-- Canonical video/audio codec name stored from the indexer probe (`h264`,
-- `h265`, `av1`, ...). Existing rows stay NULL and are backfilled by the next
-- sync.
ALTER TABLE media ADD COLUMN codec TEXT;
