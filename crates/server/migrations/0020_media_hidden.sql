-- Per-media hidden flag. Hidden media is only visible to administrators who
-- explicitly opt in with `show_hidden=1`; for everybody else it behaves like
-- an absent row in lists and previews.
ALTER TABLE media ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0
    CHECK (hidden IN (0, 1));

CREATE INDEX idx_media_hidden ON media (hidden);
