-- No source can see what software calls. These two tables hold what is known about that besides the connections.

-- Somebody has said that petak knows everything this group calls, even when that is nothing.
CREATE TABLE known_calls (
    asset_id  uuid PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    set_by    uuid REFERENCES users (id) ON DELETE SET NULL,
    set_at    timestamptz NOT NULL DEFAULT now()
);

-- A connection that a source allows, such as by a network policy. Nobody has seen it, so it is no edge, and it never
-- gets a line on the map. A person decides whether it is one.
CREATE TABLE call_clues (
    from_id    uuid NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    to_id      uuid NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    source_id  uuid NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    evidence   jsonb NOT NULL,   -- the same as for an edge
    PRIMARY KEY (from_id, to_id, source_id),
    CHECK (from_id <> to_id)
);
CREATE INDEX call_clues_to ON call_clues (to_id);
CREATE INDEX call_clues_source ON call_clues (source_id);
