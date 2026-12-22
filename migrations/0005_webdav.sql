ALTER TABLE settings ADD COLUMN webdav_enabled boolean NOT NULL DEFAULT false;

-- One password per device that opens the drive over WebDAV. Only a hash is stored.
CREATE TABLE app_passwords (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    name text NOT NULL,
    hash bytea NOT NULL UNIQUE,
    read_only boolean NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_used timestamptz,
    last_ip text
);
CREATE INDEX app_passwords_user ON app_passwords (user_id);

-- The file an upload replaces, when it was chosen by id and not by name.
ALTER TABLE uploads ADD COLUMN item_id uuid REFERENCES items ON DELETE CASCADE;
