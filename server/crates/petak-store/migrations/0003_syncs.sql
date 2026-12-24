-- When the last sync finished is asked every two seconds, however many syncs there were.
CREATE INDEX sync_runs_finished ON sync_runs (finished_at) WHERE status IN ('complete', 'partial');
