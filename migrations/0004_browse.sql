-- Pictures made from a file version, kept encrypted in /data/thumbs under this id. Page 0 is the
-- thumbnail, pages from 1 are the preview. The keys are NULL when the file could not be drawn.
CREATE TABLE previews (
    id uuid PRIMARY KEY,
    version_id uuid NOT NULL REFERENCES versions ON DELETE CASCADE,
    page integer NOT NULL,
    pages integer NOT NULL,
    size bigint NOT NULL,
    dek_wrapped bytea,
    nonce_prefix bytea,
    UNIQUE (version_id, page)
);

CREATE TABLE stars (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    item_id uuid NOT NULL REFERENCES items ON DELETE CASCADE,
    PRIMARY KEY (user_id, item_id)
);
CREATE INDEX stars_item ON stars (item_id);

-- Files a user opened, downloaded or uploaded, with the last time.
CREATE TABLE recents (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    item_id uuid NOT NULL REFERENCES items ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, item_id)
);
CREATE INDEX recents_item ON recents (item_id);

-- An item's activity list looks up audit rows by item and by link.
CREATE INDEX audit_log_item ON audit_log ((details->>'id'));
CREATE INDEX audit_log_link ON audit_log ((details->>'link')) WHERE details->>'link' IS NOT NULL;

ALTER TABLE links DROP CONSTRAINT links_access_check;
ALTER TABLE links ADD CONSTRAINT links_access_check CHECK (access IN ('view', 'download', 'edit', 'file_drop'));
