-- petak: first schema. PostgreSQL 18.

CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE TABLE teams (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name        text NOT NULL,
    channel     text,                    -- where to reach the team, such as #team-payment
    city_slot   integer UNIQUE,          -- fixed place on the city grid, so districts never move
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX teams_name_key ON teams (lower(name));

CREATE TABLE users (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    email         text NOT NULL,
    display_name  text NOT NULL,
    password_hash text,                  -- argon2id; null once single sign-on is used
    role          text NOT NULL CHECK (role IN ('viewer', 'editor', 'admin')),
    disabled_at   timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_email_key ON users (lower(email));

CREATE TABLE sessions (
    token_hash  text PRIMARY KEY,              -- the cookie value is never stored
    user_id     uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at  timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz NOT NULL
);
CREATE INDEX sessions_user ON sessions (user_id);

CREATE TABLE sources (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    kind        text NOT NULL CHECK (kind IN ('kubernetes', 'csv')),
    name        text NOT NULL UNIQUE,
    config      jsonb NOT NULL DEFAULT '{}',   -- never credentials
    token_hash  text,                          -- hash of the token the collector sends
    accept_small boolean NOT NULL DEFAULT false, -- an admin allowed the next snapshot to be much smaller
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE sync_runs (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    source_id    uuid NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    status       text NOT NULL CHECK (status IN ('running', 'complete', 'partial', 'failed')),
    started_at   timestamptz NOT NULL DEFAULT now(),
    finished_at  timestamptz,
    seen         integer NOT NULL DEFAULT 0,
    added        integer NOT NULL DEFAULT 0,
    missing      integer NOT NULL DEFAULT 0,
    problems     jsonb NOT NULL DEFAULT '[]',  -- what could not be read, in plain words
    CHECK ((status = 'running') = (finished_at IS NULL))
);
CREATE INDEX sync_runs_latest ON sync_runs (source_id, started_at DESC);

CREATE TABLE team_rules (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    position    integer NOT NULL,              -- lower wins
    enabled     boolean NOT NULL DEFAULT true,
    field       text NOT NULL CHECK (field IN ('namespace', 'label', 'name', 'type', 'source')),
    label_key   text,
    patterns    text[] NOT NULL CHECK (cardinality(patterns) > 0),   -- any may match; * matches anything
    team_id     uuid NOT NULL REFERENCES teams (id) ON DELETE CASCADE,
    CHECK ((field = 'label') = (label_key IS NOT NULL)),
    CONSTRAINT team_rules_position_key UNIQUE (position) DEFERRABLE INITIALLY DEFERRED
);

CREATE TABLE assets (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source_id      uuid NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    external_id    text NOT NULL,              -- stable name inside the source
    parent_id      uuid REFERENCES assets (id) ON DELETE CASCADE,   -- set on members, null on groups
    type           text NOT NULL,              -- id from web/src/icons/assets.json, or 'unknown'
    raw_type       text NOT NULL,              -- what the source called it
    technology     text,                       -- id from web/src/icons/technologies.json
    name           text NOT NULL,
    search_name    text GENERATED ALWAYS AS (lower(translate(name, '-_./', '    '))) STORED,
    namespace      text,
    labels         jsonb NOT NULL DEFAULT '{}',
    details        jsonb NOT NULL DEFAULT '{}',   -- never secret values
    source_team_id uuid REFERENCES teams (id) ON DELETE SET NULL,   -- the team the source itself named
    team_id        uuid REFERENCES teams (id) ON DELETE SET NULL,   -- worked out, never set directly
    team_reason    text CHECK (team_reason IN ('manual', 'source', 'rule', 'parent')),
    team_rule_id   uuid REFERENCES team_rules (id) ON DELETE SET NULL,
    first_seen_at  timestamptz NOT NULL DEFAULT now(),
    last_seen_at   timestamptz NOT NULL DEFAULT now(),
    missing_since  timestamptz,
    UNIQUE (source_id, external_id),
    CHECK (parent_id <> id)
);
CREATE INDEX assets_search ON assets USING gin (search_name gin_trgm_ops);
CREATE INDEX assets_parent ON assets (parent_id, search_name, id) WHERE parent_id IS NOT NULL;
CREATE INDEX assets_team_groups ON assets (team_id) WHERE parent_id IS NULL;
CREATE INDEX assets_labels ON assets USING gin (labels jsonb_path_ops);

-- A person's choice. Kept apart so that a sync or a rule can never overwrite it.
CREATE TABLE manual_owners (
    asset_id  uuid PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    team_id   uuid NOT NULL REFERENCES teams (id) ON DELETE CASCADE,
    set_by    uuid REFERENCES users (id) ON DELETE SET NULL,
    set_at    timestamptz NOT NULL DEFAULT now()
);

-- from_id needs to_id. When to_id fails, from_id is affected.
CREATE TABLE edges (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    from_id        uuid NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    to_id          uuid NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    kind           text NOT NULL CHECK (kind IN ('calls', 'uses', 'runs_on')),
    source_id      uuid REFERENCES sources (id) ON DELETE CASCADE,   -- null when a person added it
    evidence       jsonb NOT NULL DEFAULT '{}',   -- how we know, shown on the Routes page
    last_seen_at   timestamptz NOT NULL DEFAULT now(),
    missing_since  timestamptz,
    CHECK (from_id <> to_id),
    UNIQUE NULLS NOT DISTINCT (from_id, to_id, kind, source_id)
);
CREATE INDEX edges_to ON edges (to_id);

-- A named business journey, drawn as a coloured line. People define these.
CREATE TABLE flows (
    id     uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name   text NOT NULL UNIQUE,
    color  smallint NOT NULL CHECK (color BETWEEN 0 AND 3)   -- place in the line palette
);
CREATE TABLE flow_edges (
    flow_id  uuid NOT NULL REFERENCES flows (id) ON DELETE CASCADE,
    edge_id  uuid NOT NULL REFERENCES edges (id) ON DELETE CASCADE,
    PRIMARY KEY (flow_id, edge_id)
);

-- What the map noticed, for "Changed recently" on Home. Not the same as audit_log, which records people.
CREATE TABLE changes (
    id        bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at        timestamptz NOT NULL DEFAULT now(),
    kind      text NOT NULL CHECK (kind IN ('asset_added', 'asset_missing', 'members_missing', 'asset_returned', 'edge_added', 'edge_missing', 'owner_changed')),
    asset_id  uuid NOT NULL REFERENCES assets (id) ON DELETE CASCADE,   -- always a group
    other_id  uuid REFERENCES assets (id) ON DELETE CASCADE,            -- the other end of an edge
    details   jsonb NOT NULL DEFAULT '{}'
);
CREATE INDEX changes_recent ON changes (at DESC);

CREATE TABLE audit_log (
    id       bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at       timestamptz NOT NULL DEFAULT now(),
    user_id  uuid REFERENCES users (id) ON DELETE SET NULL,
    action   text NOT NULL,
    target   text NOT NULL,
    before   jsonb,
    after    jsonb
);
CREATE INDEX audit_log_recent ON audit_log (at DESC);

-- Raised by every change that alters the graph. The API reloads its copy when this moves.
CREATE TABLE graph_version (
    only_row  boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    version   bigint NOT NULL DEFAULT 0
);
INSERT INTO graph_version DEFAULT VALUES;
