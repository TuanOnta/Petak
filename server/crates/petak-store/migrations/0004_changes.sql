-- What changed about some assets, the newest first.
CREATE INDEX changes_asset ON changes (asset_id, id DESC);
