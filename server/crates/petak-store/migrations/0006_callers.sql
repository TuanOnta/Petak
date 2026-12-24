-- Who started or stopped calling an asset, the newest first.
CREATE INDEX changes_other ON changes (other_id, id DESC) WHERE other_id IS NOT NULL;
