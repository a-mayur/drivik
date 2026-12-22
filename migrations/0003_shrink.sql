ALTER TABLE settings
    ADD COLUMN shrink_enabled boolean NOT NULL DEFAULT true,
    ADD COLUMN shrink_default_level text NOT NULL DEFAULT 'low'
        CHECK (shrink_default_level IN ('low', 'medium', 'high', 'extra')),
    ADD COLUMN original_policy text NOT NULL DEFAULT 'keep_days'
        CHECK (original_policy IN ('keep', 'replace', 'keep_days')),
    ADD COLUMN original_keep_days integer NOT NULL DEFAULT 30,
    ADD COLUMN strip_metadata boolean NOT NULL DEFAULT true,
    ADD COLUMN shrink_generic_zstd boolean NOT NULL DEFAULT false,
    ADD COLUMN shrink_workers integer NOT NULL DEFAULT 1,
    ADD COLUMN hw_accel text NOT NULL DEFAULT 'off' CHECK (hw_accel IN ('off', 'vaapi', 'qsv', 'nvenc'));

-- A shrunk version points at the version it was made from. That original is purged after
-- keep_until, or kept for good while keep_until is NULL.
ALTER TABLE versions
    ADD COLUMN shrunk_from uuid REFERENCES versions ON DELETE SET NULL,
    ADD COLUMN original_size bigint,
    ADD COLUMN original_name text,
    ADD COLUMN shrink_level text,
    ADD COLUMN shrink_note text,
    ADD COLUMN keep_until timestamptz;

CREATE TABLE shrink_jobs (
    id uuid PRIMARY KEY,
    item_id uuid NOT NULL REFERENCES items ON DELETE CASCADE,
    -- The version to shrink. If the file gets a new version first, the job's result is dropped.
    version_id uuid REFERENCES versions ON DELETE SET NULL,
    level text NOT NULL CHECK (level IN ('low', 'medium', 'high', 'extra')),
    requested_by uuid REFERENCES users ON DELETE SET NULL,
    status text NOT NULL CHECK (status IN ('queued', 'running', 'done', 'no_gain', 'failed', 'cancelled')),
    progress smallint NOT NULL DEFAULT 0,
    -- How the file was shrunk, why it was kept, or why the job failed. Shown to users.
    note text,
    original_size bigint NOT NULL,
    output_size bigint,
    created_at timestamptz NOT NULL DEFAULT now(),
    started_at timestamptz,
    finished_at timestamptz
);
CREATE INDEX shrink_jobs_status ON shrink_jobs (status, created_at);
CREATE INDEX shrink_jobs_item ON shrink_jobs (item_id);
-- One queued or running job per file.
CREATE UNIQUE INDEX shrink_jobs_active ON shrink_jobs (item_id) WHERE status IN ('queued', 'running');
