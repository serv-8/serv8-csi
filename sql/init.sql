-- SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
-- SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
-- SPDX-FileCopyrightText: Copyright Contributors to the Serv8:CSI
-- SPDX-License-Identifier: Apache-2.0

-- Serv8:CSI - the improvement register and the optimisation scan. Three domain
-- tables, all env-scoped and FORCE-RLS (design `serv8-csi/DESIGN.md`
-- section 3).

CREATE SCHEMA IF NOT EXISTS csi;

CREATE TABLE IF NOT EXISTS csi.optimisation_findings (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    -- A stable hash of the action pattern, so the same pattern does not produce
    -- a new finding weekly.
    signature       TEXT NOT NULL,
    occurrence_count INTEGER NOT NULL DEFAULT 1,
    mechanical      BOOLEAN NOT NULL DEFAULT false,
    proposed_skill_ref TEXT,
    state           TEXT NOT NULL DEFAULT 'new'
        CHECK (state IN ('new', 'promoted', 'dismissed')),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT optimisation_findings_signature_key UNIQUE (env_id, signature)
);

CREATE TABLE IF NOT EXISTS csi.improvement_entries (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    title           TEXT NOT NULL,
    state           TEXT NOT NULL DEFAULT 'proposed'
        CHECK (state IN ('proposed', 'accepted', 'in_progress', 'completed',
                         'rejected', 'abandoned')),
    -- An entry without a named owner and an expected benefit is not accepted
    -- into the register. Both columns are non-empty by construction.
    owner_sub       TEXT NOT NULL,
    expected_benefit TEXT NOT NULL,
    expected_roi    DOUBLE PRECISION,
    realised_roi    DOUBLE PRECISION,
    process_id      UUID,
    source          TEXT NOT NULL DEFAULT 'manual' CHECK (source IN ('manual', 'optimisation')),
    finding_id      UUID REFERENCES csi.optimisation_findings (id) ON DELETE SET NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at    TIMESTAMPTZ,
    CONSTRAINT improvement_entries_owner CHECK (owner_sub <> ''),
    CONSTRAINT improvement_entries_benefit CHECK (expected_benefit <> ''),
    -- A realised return only exists on a completed entry.
    CONSTRAINT improvement_entries_realised CHECK (
        realised_roi IS NULL OR state = 'completed'
    )
);

CREATE INDEX IF NOT EXISTS idx_csi_improvements_state
    ON csi.improvement_entries (env_id, state);

CREATE TABLE IF NOT EXISTS csi.finding_evidence (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    finding_id      UUID REFERENCES csi.optimisation_findings (id) ON DELETE CASCADE,
    improvement_id  UUID REFERENCES csi.improvement_entries (id) ON DELETE CASCADE,
    kind            TEXT NOT NULL CHECK (kind IN ('ticket_cluster', 'metric', 'model_rationale')),
    -- Bounded: summaries and counts, never full ticket bodies.
    payload         JSONB NOT NULL DEFAULT '{}',
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

DO $$
DECLARE t TEXT;
BEGIN
    FOR t IN
        SELECT c.relname FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'csi' AND c.relkind = 'r'
          AND c.relname NOT IN ('outbox', 'audit_journal')
    LOOP
        EXECUTE format('ALTER TABLE csi.%I ENABLE ROW LEVEL SECURITY', t);
        EXECUTE format('ALTER TABLE csi.%I FORCE ROW LEVEL SECURITY', t);
        EXECUTE format('DROP POLICY IF EXISTS %I_dml ON csi.%I', t, t);
        EXECUTE format(
            'CREATE POLICY %I_dml ON csi.%I '
            'USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id()) '
            'WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id())',
            t, t);
    END LOOP;
END $$;

CREATE TABLE IF NOT EXISTS csi.outbox (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    event_type      TEXT NOT NULL,
    stream_family   TEXT NOT NULL,
    payload         JSONB NOT NULL,
    publisher_id_token  TEXT,
    publisher_subject   TEXT,
    relayed         BOOLEAN NOT NULL DEFAULT false,
    relayed_at      TIMESTAMPTZ,
    relay_attempts  INT NOT NULL DEFAULT 0,
    next_retry_at   TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_csi_outbox_unrelayed
    ON csi.outbox (created_at) WHERE relayed = false;
ALTER TABLE csi.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE csi.outbox FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS outbox_select ON csi.outbox;
CREATE POLICY outbox_select ON csi.outbox FOR SELECT
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
DROP POLICY IF EXISTS outbox_insert ON csi.outbox;
CREATE POLICY outbox_insert ON csi.outbox FOR INSERT
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
DROP POLICY IF EXISTS outbox_update ON csi.outbox;
CREATE POLICY outbox_update ON csi.outbox FOR UPDATE
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

CREATE OR REPLACE FUNCTION csi.csi_notify_outbox() RETURNS TRIGGER
LANGUAGE plpgsql AS $fn$
BEGIN
    PERFORM pg_notify('csi_outbox_changed', '');
    RETURN NEW;
END;
$fn$;
DROP TRIGGER IF EXISTS outbox_notify_trigger ON csi.outbox;
CREATE TRIGGER outbox_notify_trigger
    AFTER INSERT ON csi.outbox
    FOR EACH ROW EXECUTE FUNCTION csi.csi_notify_outbox();

CREATE TABLE IF NOT EXISTS csi.audit_journal (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    action          TEXT NOT NULL,
    target_resource_type TEXT,
    target_resource_id    TEXT,
    actor_user_id   TEXT,
    actor_subject_type TEXT,
    severity        TEXT NOT NULL DEFAULT 'info',
    correlation_id  TEXT,
    before_state    JSONB,
    after_state     JSONB,
    details         JSONB,
    pushed          BOOLEAN NOT NULL DEFAULT false,
    pushed_at       TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_csi_audit_journal_unpushed
    ON csi.audit_journal (created_at) WHERE pushed = false;
ALTER TABLE csi.audit_journal ENABLE ROW LEVEL SECURITY;
ALTER TABLE csi.audit_journal FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS audit_journal_dml ON csi.audit_journal;
CREATE POLICY audit_journal_dml ON csi.audit_journal
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

GRANT USAGE ON SCHEMA csi TO serv8_csi_service;
GRANT SELECT, INSERT, UPDATE, DELETE ON
    csi.improvement_entries, csi.optimisation_findings, csi.finding_evidence,
    csi.outbox
    TO serv8_csi_service;

-- The audit journal is append-only to the service and updatable only for
-- the relay watermark. No DELETE: an audit trail that can be deleted is
-- not an audit trail, and the pusher is what marks a row delivered.
GRANT SELECT, INSERT, UPDATE (pushed, pushed_at) ON csi.audit_journal
    TO serv8_csi_service;
