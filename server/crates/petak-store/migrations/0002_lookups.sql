-- Finding the connections of one source, and of the hosts that members run on.
CREATE INDEX edges_source ON edges (source_id);

-- Failed sign-ins of one account, to make the next try wait.
CREATE INDEX audit_log_target ON audit_log (target, at DESC);

-- What disappeared long enough ago to be removed.
CREATE INDEX assets_missing ON assets (missing_since) WHERE missing_since IS NOT NULL;
CREATE INDEX edges_missing ON edges (missing_since) WHERE missing_since IS NOT NULL;
CREATE INDEX sessions_expiry ON sessions (expires_at);
