-- Album names, access and visibility.
--
-- `name` was the folder name; it doubles as the displayed segment in
-- breadcrumbs. `title` is an optional override, `description` is Markdown.
-- The technical folder path stays in `path` and is never changed through the
-- API. `guest_allow` becomes the readable `access` enum, and `hidden` keeps an
-- album out of lists without blocking a direct link.

ALTER TABLE albums RENAME COLUMN name TO path_name;

ALTER TABLE albums ADD COLUMN title TEXT;
ALTER TABLE albums ADD COLUMN description TEXT;
ALTER TABLE albums ADD COLUMN access TEXT NOT NULL DEFAULT 'inherit'
    CHECK (access IN ('inherit', 'private', 'members', 'public'));
ALTER TABLE albums ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0
    CHECK (hidden IN (0, 1));

UPDATE albums
   SET access = CASE guest_allow
                    WHEN 0 THEN 'private'
                    WHEN 1 THEN 'public'
                    ELSE 'inherit'
                END;

ALTER TABLE albums DROP COLUMN guest_allow;

CREATE INDEX idx_albums_access ON albums (access);
CREATE INDEX idx_albums_hidden ON albums (hidden);