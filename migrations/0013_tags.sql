-- Danbooru-style tags: a flat namespace with categories, three moderation
-- levels and a parent/child graph. A personal tag belongs to one user; an
-- approved tag has no owner and is visible to everybody.

CREATE TABLE tags (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL COLLATE NOCASE,
    category   TEXT    NOT NULL DEFAULT 'general'
                       CHECK (category IN ('general', 'character', 'copyright', 'meta', 'personal')),
    state      TEXT    NOT NULL DEFAULT 'personal'
                       CHECK (state IN ('approved', 'pending', 'rejected', 'personal')),
    -- NULL for approved/global tags; the owner for personal and pending tags.
    owner_id   INTEGER REFERENCES users (id) ON DELETE CASCADE,
    created_at TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    CHECK ((owner_id IS NULL AND state IN ('approved', 'pending'))
        OR (owner_id IS NOT NULL AND state IN ('personal', 'pending', 'rejected')))
);

-- Global names are unique; personal/pending names are unique per owner.
CREATE UNIQUE INDEX idx_tags_global_name ON tags (name)
    WHERE owner_id IS NULL;
CREATE UNIQUE INDEX idx_tags_owner_name ON tags (owner_id, name)
    WHERE owner_id IS NOT NULL;
CREATE INDEX idx_tags_state ON tags (state);
CREATE INDEX idx_tags_category ON tags (category);

-- Directed graph. Cycles are rejected by the application before insert.
CREATE TABLE tag_relations (
    parent_id INTEGER NOT NULL REFERENCES tags (id) ON DELETE CASCADE,
    child_id  INTEGER NOT NULL REFERENCES tags (id) ON DELETE CASCADE,
    PRIMARY KEY (parent_id, child_id),
    CHECK (parent_id <> child_id)
);

CREATE INDEX idx_tag_relations_child_id ON tag_relations (child_id);

-- A tag can be attached to one media row, to an album itself, or to every
-- media row in an album subtree (`scope = 'subtree'`).
CREATE TABLE tag_targets (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    tag_id     INTEGER NOT NULL REFERENCES tags (id) ON DELETE CASCADE,
    media_id   INTEGER REFERENCES media (id) ON DELETE CASCADE,
    album_id   INTEGER REFERENCES albums (id) ON DELETE CASCADE,
    scope      TEXT    NOT NULL CHECK (scope IN ('media', 'album', 'subtree')),
    created_at TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    CHECK ((scope = 'media' AND media_id IS NOT NULL AND album_id IS NULL)
        OR (scope IN ('album', 'subtree') AND album_id IS NOT NULL AND media_id IS NULL))
);

CREATE UNIQUE INDEX idx_tag_targets_media ON tag_targets (tag_id, media_id)
    WHERE scope = 'media';
CREATE UNIQUE INDEX idx_tag_targets_album ON tag_targets (tag_id, album_id, scope)
    WHERE scope IN ('album', 'subtree');
CREATE INDEX idx_tag_targets_media_id ON tag_targets (media_id);
CREATE INDEX idx_tag_targets_album_id ON tag_targets (album_id);