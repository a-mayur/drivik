CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE TABLE settings (
    id integer PRIMARY KEY CHECK (id = 1),
    key_check bytea NOT NULL,
    trash_days integer NOT NULL DEFAULT 30,
    audit_days integer NOT NULL DEFAULT 365,
    session_idle_hours integer NOT NULL DEFAULT 12
);

CREATE TABLE users (
    id uuid PRIMARY KEY,
    username text NOT NULL,
    display_name text NOT NULL,
    password_hash text NOT NULL,
    role text NOT NULL CHECK (role IN ('admin', 'user', 'readonly')),
    disabled boolean NOT NULL DEFAULT false,
    must_change_password boolean NOT NULL DEFAULT false,
    failed_logins integer NOT NULL DEFAULT 0,
    locked_until timestamptz,
    last_active timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_username ON users (lower(username));

CREATE TABLE sessions (
    id uuid PRIMARY KEY,
    token_hash bytea NOT NULL UNIQUE,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_seen timestamptz NOT NULL DEFAULT now(),
    ip text,
    user_agent text
);
CREATE INDEX sessions_user ON sessions (user_id);

CREATE TABLE items (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL REFERENCES users,
    parent_id uuid REFERENCES items,
    kind text NOT NULL CHECK (kind IN ('folder', 'file')),
    name text NOT NULL,
    size bigint NOT NULL DEFAULT 0,
    current_version_id uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    trashed_at timestamptz,
    trash_root uuid
);
CREATE UNIQUE INDEX items_name_in_folder ON items (owner_id, parent_id, lower(name)) NULLS NOT DISTINCT
    WHERE trashed_at IS NULL;
CREATE INDEX items_parent ON items (parent_id);
CREATE INDEX items_trash_root ON items (trash_root) WHERE trash_root IS NOT NULL;
CREATE INDEX items_name_trgm ON items USING gin (lower(name) gin_trgm_ops);

CREATE TABLE versions (
    id uuid PRIMARY KEY,
    item_id uuid NOT NULL REFERENCES items ON DELETE CASCADE,
    size bigint NOT NULL,
    dek_wrapped bytea NOT NULL,
    nonce_prefix bytea NOT NULL,
    created_by uuid REFERENCES users,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX versions_item ON versions (item_id);

CREATE TABLE uploads (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    owner_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    parent_id uuid REFERENCES items ON DELETE CASCADE,
    name text NOT NULL,
    size bigint NOT NULL,
    on_conflict text NOT NULL CHECK (on_conflict IN ('fail', 'rename', 'replace')),
    received bigint NOT NULL DEFAULT 0,
    dek_wrapped bytea NOT NULL,
    nonce_prefix bytea NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE audit_log (
    id bigserial PRIMARY KEY,
    at timestamptz NOT NULL DEFAULT now(),
    actor_id uuid,
    actor text NOT NULL,
    ip text,
    user_agent text,
    action text NOT NULL,
    target text NOT NULL DEFAULT '',
    result text NOT NULL CHECK (result IN ('ok', 'denied', 'failed')),
    details jsonb NOT NULL DEFAULT '{}'
);
CREATE INDEX audit_log_at ON audit_log (at DESC);
CREATE INDEX audit_log_actor ON audit_log (actor_id);

CREATE FUNCTION audit_log_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' AND current_setting('drivik.audit_purge', true) = 'on' THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'audit_log is append-only';
END
$$;
CREATE TRIGGER audit_log_no_change BEFORE UPDATE OR DELETE ON audit_log
    FOR EACH ROW EXECUTE FUNCTION audit_log_guard();
CREATE TRIGGER audit_log_no_truncate BEFORE TRUNCATE ON audit_log
    FOR EACH STATEMENT EXECUTE FUNCTION audit_log_guard();
