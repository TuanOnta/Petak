-- What people know about a group and no source can tell: what to do when it fails, and where that is written down.
-- Kept apart from the asset, so that a sync can never overwrite it.
CREATE TABLE notes (
    asset_id  uuid PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    text      text NOT NULL,
    link      text,                          -- http or https, and never with a password in it
    set_by    uuid REFERENCES users (id) ON DELETE SET NULL,
    set_at    timestamptz NOT NULL DEFAULT now(),
    CHECK (text <> '' OR link IS NOT NULL)
);
