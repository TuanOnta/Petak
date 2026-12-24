-- A program that may ask one question: what is affected when this fails, and whom to call. It is no person. It cannot
-- sign in, look at the map, or change anything.
CREATE TABLE bots (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name          text NOT NULL UNIQUE,
    token_hash    text NOT NULL UNIQUE,   -- SHA-256. The token itself is only shown once
    created_by    uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    last_used_at  timestamptz
);
