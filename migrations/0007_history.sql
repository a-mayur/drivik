-- Old versions are kept this long and at most this many per file. 0 days keeps none.
ALTER TABLE settings
    ADD COLUMN version_keep_days integer NOT NULL DEFAULT 30,
    ADD COLUMN version_keep_count integer NOT NULL DEFAULT 20;

-- An old version has the time it was replaced and the name the file had then. An original that is still
-- kept beside its shrunk copy has no replaced_at; keep_until or the admin's setting decides about it.
ALTER TABLE versions
    ADD COLUMN replaced_at timestamptz,
    ADD COLUMN name text;

UPDATE versions o SET name = s.original_name FROM versions s WHERE s.shrunk_from = o.id;
-- Leftovers of saves that happened at the same moment, before saving locked the file.
UPDATE versions v SET replaced_at = now(), name = i.name FROM items i
    WHERE i.id = v.item_id AND i.current_version_id <> v.id AND v.keep_until IS NULL
    AND NOT EXISTS (SELECT 1 FROM versions s WHERE s.shrunk_from = v.id);

-- Every deleted version is looked up here, to clear the link from its shrunk copy.
CREATE INDEX versions_shrunk_from ON versions (shrunk_from) WHERE shrunk_from IS NOT NULL;
CREATE INDEX versions_replaced ON versions (item_id, replaced_at DESC) WHERE replaced_at IS NOT NULL;
