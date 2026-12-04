CREATE EXTENSION IF NOT EXISTS "pgcrypto";

CREATE TABLE IF NOT EXISTS documents (
    id TEXT PRIMARY KEY,
    doc_type TEXT NOT NULL CHECK (doc_type IN ('invoice', 'lease', 'market_report')),
    title TEXT NOT NULL,
    current_version INT NOT NULL DEFAULT 1,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS document_versions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    version INT NOT NULL,
    file_path TEXT NOT NULL,
    file_sha256 TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('queued', 'extracting', 'extracted', 'failed', 'superseded')),
    parsed_text TEXT,
    ocr_engine TEXT,
    llm_prompt TEXT,
    llm_raw_response TEXT,
    error_message TEXT,
    attempt_count INT NOT NULL DEFAULT 0,
    locked_until TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (document_id, version)
);

CREATE INDEX IF NOT EXISTS idx_doc_versions_status_lock
    ON document_versions (status, locked_until);

CREATE INDEX IF NOT EXISTS idx_doc_versions_doc_ver
    ON document_versions (document_id, version DESC);

CREATE TABLE IF NOT EXISTS extracted_values (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    document_version_id UUID NOT NULL REFERENCES document_versions(id) ON DELETE CASCADE,
    field_name TEXT NOT NULL,
    field_type TEXT NOT NULL,
    extracted_value TEXT,
    evidence_quote TEXT,
    evidence_normalized TEXT,
    is_gap BOOLEAN NOT NULL DEFAULT FALSE,
    gap_reason TEXT,
    review_status TEXT NOT NULL DEFAULT 'pending' CHECK (review_status IN ('pending', 'approved', 'corrected')),
    corrected_value TEXT,
    review_note TEXT,
    reviewed_at TIMESTAMPTZ,
    carried_over BOOLEAN NOT NULL DEFAULT FALSE,
    carried_from_value_id UUID REFERENCES extracted_values(id) ON DELETE SET NULL,
    previous_value_id UUID REFERENCES extracted_values(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (document_version_id, field_name)
);

CREATE INDEX IF NOT EXISTS idx_extracted_values_version
    ON extracted_values (document_version_id);
