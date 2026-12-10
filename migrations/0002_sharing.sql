ALTER TABLE settings
    ADD COLUMN link_max_days integer NOT NULL DEFAULT 30,
    ADD COLUMN link_password_required boolean NOT NULL DEFAULT false;

ALTER TABLE users ADD COLUMN shared_seen_at timestamptz NOT NULL DEFAULT now();

CREATE TABLE grants (
    item_id uuid NOT NULL REFERENCES items ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    role text NOT NULL CHECK (role IN ('viewer', 'editor')),
    granted_by uuid REFERENCES users ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (item_id, user_id)
);
CREATE INDEX grants_user ON grants (user_id);

CREATE TABLE links (
    id uuid PRIMARY KEY,
    item_id uuid NOT NULL REFERENCES items ON DELETE CASCADE,
    created_by uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    token_hash bytea NOT NULL UNIQUE,
    token_sealed bytea NOT NULL,
    access text NOT NULL CHECK (access IN ('download', 'edit', 'file_drop')),
    expires_at timestamptz NOT NULL,
    password_hash text,
    max_downloads integer CHECK (max_downloads > 0),
    downloads integer NOT NULL DEFAULT 0,
    reason text NOT NULL,
    status text NOT NULL CHECK (status IN ('pending', 'active', 'rejected', 'revoked')),
    -- Bumped on every change, so an approval only covers the settings the admin saw.
    revision integer NOT NULL DEFAULT 1,
    reviewed_by uuid REFERENCES users ON DELETE SET NULL,
    reviewed_at timestamptz,
    review_note text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX links_item ON links (item_id);
CREATE INDEX links_status ON links (status);

-- A visitor who entered a link's password. Only valid for the link revision it was made for.
CREATE TABLE link_unlocks (
    token_hash bytea PRIMARY KEY,
    link_id uuid NOT NULL REFERENCES links ON DELETE CASCADE,
    revision integer NOT NULL,
    expires_at timestamptz NOT NULL
);

ALTER TABLE uploads
    ALTER COLUMN user_id DROP NOT NULL,
    ADD COLUMN link_id uuid REFERENCES links ON DELETE CASCADE,
    ADD CONSTRAINT uploads_uploader CHECK ((user_id IS NULL) <> (link_id IS NULL));
