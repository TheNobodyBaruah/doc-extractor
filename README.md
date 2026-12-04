![DocReview System Architecture](docs/architecture.png)

# DocReview — Verified PDF Extraction & Human Review Platform

An end-to-end document extraction and verification platform built for the **100xdevs WinterArc Bootcamp** assignment. Clients upload PDFs (invoices, leases, market reports); the system extracts structured fields with Google Gemini, validates every quote verbatim against the source text to prevent hallucinations, supports human approval/correction in a React UI, and carries over unaffected reviews automatically when revised versions of a document arrive.

---

## Stack Deviations & Rationale (100xdevs WinterArc Bootcamp)

> **Note for Reviewers:**
> While the **100xdevs WinterArc Bootcamp** project guidelines specified a **Node.js + TypeScript** backend and did **not** require an **OCR model**, I intentionally chose **Rust (Axum)** and a **hybrid PDF + Tesseract OCR** pipeline for two reasons:
>
> 1. **Rust + Axum Backend:** Rust is the language I am most comfortable and productive with. Its strong type system, fearless concurrency with Tokio, compile-time safety, and low memory overhead make it an ideal fit for coordinating async background workers, transactional PostgreSQL state machines, and strict evidence verification.
> 2. **Hybrid OCR Pipeline:** Although OCR was not mentioned in the assignment brief, my prior experience extracting data from real-world client PDFs showed that pure text parsers frequently break on scanned pages, flattened PDFs, or irregular encodings. Combining fast native parsing (`pdf-extract`) with a neural Tesseract LSTM OCR fallback (and an optional `OCR_MODE=always` toggle) yields noticeably cleaner, more reliable extraction results.
>
> The **React + TypeScript + Vite** frontend stack, **PostgreSQL** system of record, **Redis** ephemeral job queue, and all required API behaviors remain aligned with the assignment goals.

---

## System Architecture

```mermaid
flowchart TB
    Client["Client (React UI)"]
    API["API Server (Rust / Axum)"]

    subgraph Storage["Storage & Coordination"]
        Disk[("File Storage<br/>Raw PDFs")]
        PG[("PostgreSQL<br/>System of Record")]
        Redis[("Redis<br/>Ephemeral Job Queue")]
    end

    subgraph Pipeline["Background Processing"]
        Worker["Background Worker"]
        OCR["PDF Parser & Tesseract OCR<br/>(PDF to Text)"]
        Verify["Quote Verification &<br/>Review Carry-Over"]
    end

    Gemini(["Gemini LLM API<br/>(Structured Extraction)"])

    %% Upload & Instant Response
    Client -->|"1. Upload PDF"| API
    API -->|"2. Store raw PDF"| Disk
    API -->|"3. Save metadata & 'queued' job"| PG
    API -->|"4. Push job ID"| Redis
    API -.->|"5. Instant 202 Accepted"| Client

    %% Queue & Durability Safety Net
    Redis -->|"6. Pop job ID"| Worker
    PG -.->|"Reconciler: re-queue stalled/lost jobs"| Redis

    %% Async Extraction Flow
    Worker -->|"7. Claim job ('extracting')"| PG
    Worker -->|"8. Start parsing"| OCR
    Disk -->|"Read PDF"| OCR
    OCR -->|"9. Save parsed text"| PG
    OCR -->|"10. Send text + expected fields"| Gemini
    Gemini -->|"11. Return JSON values + quotes"| Verify
    PG -->|"12. Load prior version reviews"| Verify
    Verify -->|"13. Save verified fields/gaps ('extracted')"| PG

    %% Polling & Human Review
    Client <-->|"14. Poll status & submit Approve/Correct"| API
    API <-->|"Read results / Save reviews"| PG
```

### Tech Stack Summary

| Layer | Technology |
|---|---|
| **Backend API & Workers** | Rust (Edition 2021), Axum 0.8, Tokio, SQLx 0.8, Reqwest |
| **PDF & OCR Engine** | `pdf-extract` (native) + `pdftoppm` (300 DPI) + Tesseract LSTM OCR (`--oem 1 --psm 6`) |
| **LLM Extraction** | Google Gemini API (`gemini-2.5-flash`, Structured JSON Outputs, `temperature: 0.0`) |
| **System of Record** | PostgreSQL 16 |
| **Ephemeral Job Queue** | Redis 7 (`LPUSH` / `BRPOP` + deduplication set) |
| **Frontend UI** | React 18, TypeScript, Vite 6, Tailwind CSS 3, Lucide Icons |

---

## Quick Start & What to Click First

### 1. Prepare Fixtures & Environment

Place the 4 fixture PDFs (`invoice-001.pdf`, `invoice-001.v2.pdf`, `lease-excerpt-001.pdf`, `market-report-excerpt-001.pdf`) inside `./fixtures/documents/` alongside `fixtures/documents.json` and `fixtures/expected-fields.json`.

Copy `.env.example` to `.env` at the repository root and set your `GEMINI_API_KEY`:

```bash
cp .env.example .env
# Edit .env and set GEMINI_API_KEY=<your_api_key>
```

### 2. Run with Docker Compose (Recommended)

```bash
docker compose up --build
```

This starts PostgreSQL (`5432`), Redis (`6379`), the Rust/Axum backend with `tesseract-ocr` and `poppler-utils` (`8080`), and the React/Vite UI (`5173`). Database migrations run automatically on backend startup.

#### Running Locally (Without Docker for App Services)

1. Start PostgreSQL and Redis locally and ensure `DATABASE_URL` and `REDIS_URL` in `.env` match.
2. Install system OCR dependencies (`tesseract-ocr`, `tesseract-ocr-eng`, and `poppler-utils`).
3. Start the backend:
   ```bash
   cd backend && cargo run
   ```
4. Start the frontend:
   ```bash
   cd frontend && npm install && npm run dev
   ```

### 3. What to Click First

Open **`http://localhost:5173`**:

1. **Observe Automatic v1 Seeding:** On startup (`SEED_ON_STARTUP=true`), only **version 1** of the three fixture documents (`doc-invoice-001`, `doc-lease-001`, `doc-report-001`) is seeded and extracted asynchronously. Watch the status badges transition from `Queued` -> `Extracting` -> `Extracted`.
2. **Review the Invoice (v1):** Click **Invoice — Meridian Office Supplies**. Hover or click any field card to see its verified verbatim source quote highlighted inside the full parsed document text pane on the right. Approve or correct all 5 fields.
3. **Test Re-Extraction & Review Carry-Over (v2):** Click **Upload New Version** and select `fixtures/documents/invoice-001.v2.pdf`.
   - The 3 unchanged fields (`invoice_number`, `issue_date`, `vendor_name`) automatically show **Carried Over** with their prior approval/correction preserved.
   - The 2 modified fields (`due_date`, `total_amount`) return to **Needs Review** with an inline diff box displaying v1's previous value, quote, and review note.
   - Use the **Version Selector** dropdown in the header to switch back to `v1` and verify that historical text, quotes, and reviews remain intact and queryable.
4. **Inspect Gap Detection:** Open **Market report excerpt — Eastport Rental Market, Q3** to see missing fields (such as `median_household_income`) surfaced explicitly as a visible **Gap** with a reason rather than a guessed value.

---

## Database Schema

All durable application state lives in PostgreSQL (`backend/migrations/20260101000001_init.sql`).

### Entity Relationships

```text
documents (1) ────────< (N) document_versions (1) ────────< (N) extracted_values
                                                                  │    │
                                   carried_from_value_id ─────────┘    │
                                   previous_value_id ──────────────────┘
```

### Complete SQL Definition

```sql
CREATE EXTENSION IF NOT EXISTS "pgcrypto";

-- 1. Logical document container
CREATE TABLE IF NOT EXISTS documents (
    id TEXT PRIMARY KEY,
    doc_type TEXT NOT NULL CHECK (doc_type IN ('invoice', 'lease', 'market_report')),
    title TEXT NOT NULL,
    current_version INT NOT NULL DEFAULT 1,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 2. Immutable per-upload version record & job state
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

-- 3. Extracted values, verbatim evidence, human reviews & version lineage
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
```

### Why This Schema Works

- **Version Isolation (`document_versions`):** Each uploaded PDF creates a new immutable row uniquely identified by `(document_id, version)`. Storing `parsed_text`, `ocr_engine`, `llm_prompt`, and `llm_raw_response` directly on the version row guarantees that evidence verification, UI text highlighting, and debugging for version *N* always operate against version *N*'s exact parsed text—even after version *N+1* is uploaded.
- **Extraction Idempotency (`UNIQUE (document_version_id, field_name)`):** Combined with an `ON CONFLICT ... DO UPDATE` upsert inside a `SELECT ... FOR UPDATE` transaction, extracting the same document version twice (due to retries, crash recovery, or duplicate queue deliveries) can never create duplicate field rows.
- **Non-Destructive Review Model (`extracted_value` beside `corrected_value`):** Human corrections never overwrite the original LLM output. `extracted_value` remains immutable for auditability and accuracy tracking, while `corrected_value`, `review_note`, and `reviewed_at` record the reviewer's override. The API computes `effective_value` (`corrected_value` when corrected, otherwise `extracted_value`) for consistent rendering.
- **Explicit Cross-Version Lineage:** Two self-referencing foreign keys on `extracted_values` cleanly model revision history without destructive updates:
  - `carried_from_value_id` links an unchanged field to the exact prior row whose review was carried over.
  - `previous_value_id` links a changed field to the prior version's row so the UI can immediately display the old value, old quote, and prior review status side by side.

---

## Extraction Coordination: Redis vs. PostgreSQL

A core architectural principle of this system is drawing a strict durability boundary between **PostgreSQL** and **Redis**:

| Concern | PostgreSQL (System of Record) | Redis (Ephemeral Coordinator) |
|---|---|---|
| **Documents, Versions & Parsed Text** | Stored durably | Never stored |
| **Job Lifecycle & Leases** | `status`, `attempt_count`, `locked_until`, `error_message` | Not trusted as source of truth |
| **Work Dispatch** | Queried by reconciler if queue is lost | `doc_extract:queue` (FIFO list of `version_id`s) |
| **Deduplication** | Enforced via atomic `UPDATE ... WHERE` claim & `UNIQUE` constraints | `doc_extract:enqueued` (best-effort set) |
| **Extracted Values, Gaps & Reviews** | Stored durably in atomic transactions | Never stored |

### How Consistency Survives Crashes & `REDIS FLUSHALL`

1. **Instant Non-Blocking Uploads:** `POST /documents` and `POST /documents/{id}/versions` write the PDF to disk, commit the `document_versions` row (`status = 'queued'`) to PostgreSQL, push `version_id` to Redis on a best-effort basis, and immediately return `202 Accepted`. Uploads never block on OCR or Gemini.
2. **Atomic Lease-Based Claiming:** When a worker pops a `version_id` via `BRPOP`, it claims the job in PostgreSQL using a single atomic statement:
   ```sql
   UPDATE document_versions
   SET status = 'extracting',
       attempt_count = attempt_count + 1,
       locked_until = NOW() + make_interval(secs => $2),
       error_message = NULL,
       updated_at = NOW()
   WHERE id = $1
     AND (
       status = 'queued'
       OR (status = 'extracting' AND (locked_until IS NULL OR locked_until < NOW()))
     )
   RETURNING *
   ```
   Duplicate Redis messages or concurrent workers claiming the same version immediately no-op.
3. **PostgreSQL-to-Redis Reconciler (`backend/src/worker.rs`):** A dedicated background loop runs immediately on startup and every `RECONCILE_INTERVAL_SECS` (default `5s`):
   - **Expired Lease Recovery:** Any `extracting` row whose `locked_until` has expired (e.g., due to a mid-extraction process crash) is reset to `queued` and force-enqueued into Redis.
   - **Lost Queue Recovery (`FLUSHALL`):** Any `queued` row older than 3 seconds is re-pushed into Redis. Running `redis-cli FLUSHALL` followed by a stack restart loses zero extracted values, zero reviews, and zero job outcomes—and no document can ever get stuck in `queued` or `extracting`.
4. **Failure as a First-Class State:** Any OCR, parsing, or Gemini API error transitions the version row to `status = 'failed'` with `error_message` persisted and `locked_until = NULL`. Failed versions are clearly displayed in the UI and can be retried cleanly via `POST /documents/{id}/retry`.

---

## Key Architectural & Design Decisions

### 1. Hybrid PDF + Tesseract OCR Pipeline (`backend/src/ocr.rs`)
Controlled by `OCR_MODE`:
- **`auto` (default):** Attempts fast native extraction with `pdf-extract`. If the extracted text is sparse (fewer than 40 non-whitespace characters, indicating a scanned/image PDF), it automatically rasterizes each page at 300 DPI via `pdftoppm` and runs Tesseract's neural LSTM engine (`--oem 1 --psm 6`).
- **`always`:** Always rasterizes PDFs and extracts text via Tesseract OCR, with a graceful fallback to `pdf-extract` if system binaries are unavailable.
- **`off`:** Uses native `pdf-extract` only.

Blocking PDF/OCR work is isolated inside `tokio::task::spawn_blocking` so it never starves the async HTTP server or worker runtime.

### 2. Verbatim Hallucination Defense (`backend/src/extractor.rs`)
Gemini is invoked with `temperature: 0.0` and a strict JSON `responseSchema`, instructed to return character-for-character quotes from the document text. Before any extracted value is accepted, `verify_verbatim_evidence()` runs against version *N*'s exact `parsed_text`:
1. **Exact Substring Check:** Fast path if the quote exists verbatim in `parsed_text`.
2. **Whitespace-Normalized Byte-Offset Mapping:** PDF parsers often inject line breaks inside fields (e.g., `"Total Due:\n$5,230.29"` vs `"Total Due: $5,230.29"`). The verifier collapses whitespace while maintaining a byte-index map back to the original string—allowing line-wrap differences without permitting paraphrasing—and stores the exact verbatim slice from `parsed_text`.
3. **Rejection to Gap:** If the quote cannot be verified verbatim (or if the LLM reports the field missing), the value is **never kept**. It is stored as `is_gap = true`, `extracted_value = NULL`, with an explicit `gap_reason` explaining why.

### 3. Defining "Unchanged" Across Document Revisions
Character offsets break as soon as a revised PDF adds a header note or modifies line items above unchanged fields. Instead of positional offsets, each verified quote is stored as a whitespace-collapsed, case-exact `evidence_normalized` string.

When version *N* finishes extraction, the worker loads the latest prior `extracted` version (*< N*) and compares `evidence_normalized` per field:
- **Evidence unchanged** (including gap-to-gap continuity): If the prior version had a human decision (`approved` or `corrected`), that review, `corrected_value`, `review_note`, and `reviewed_at` are copied forward with `carried_over = true` and `carried_from_value_id` set.
- **Evidence changed:** The field resets to `review_status = 'pending'`, `carried_over = false`, and sets `previous_value_id` pointing to the prior row so the UI highlights exactly what changed alongside the prior review.

### 4. Handling Concurrent Version Uploads While Extracting
When `POST /documents/{id}/versions` arrives while an earlier version is still in flight, the handler takes a `SELECT ... FOR UPDATE` row lock on `documents` to prevent version number races, then applies a **supersede-queued / let-extracting-finish** policy:
- Any older version still sitting in `queued` is marked `superseded`, so workers skip it and prioritize the newest upload.
- Any older version already mid-flight (`extracting`) finishes quietly into its own immutable historical row without reverting `documents.current_version`, while the newly uploaded version immediately becomes `current_version` and queues for extraction.

### 5. Adaptive Polling in the React UI
The Review UI polls every **2 seconds** only while a document is actively `queued` or `extracting`, then stops on the detail view (and drops to a 10-second background refresh on the list view) once settled. Because extraction takes only a few seconds and state is persisted in PostgreSQL, adaptive polling stays completely stateless, survives backend restarts transparently, and avoids unnecessary WebSocket/SSE connection management.

---

## API Reference

| Method | Endpoint | Description |
|---|---|---|
| `GET` | `/health` | Health check (`{ "status": "ok" }`) |
| `GET` | `/documents` | List all documents with current version status and review progress |
| `POST` | `/documents` | Upload a new PDF (`multipart/form-data`: `type`, optional `title`, `file`). Returns `202 Accepted` immediately. |
| `GET` | `/documents/{id}?version=N` | Fetch latest (or historical `version=N`) document details, parsed text, values, diffs, and version history |
| `POST` | `/documents/{id}/versions` | Upload a revised PDF (`multipart/form-data`: `file`) as the next version. Returns `202 Accepted`. |
| `GET` | `/documents/{id}/progress?version=N` | Counts of `total`, `pending`, `approved`, `corrected`, `carried_over`, and `gaps` |
| `POST` | `/documents/{id}/retry?version=N` | Re-queue a `failed` or `superseded` document version |
| `POST` | `/values/{id}/review` | Submit a human review: `{ "action": "approve" \| "correct", "corrected_value"?: "...", "note"?: "..." }` |

---

## Configuration (`.env`)

| Variable | Default | Description |
|---|---|---|
| `HOST` / `PORT` | `0.0.0.0` / `8080` | Axum HTTP bind address and port |
| `DATABASE_URL` | *(required)* | PostgreSQL connection string |
| `REDIS_URL` | `redis://127.0.0.1:6379` | Redis connection string |
| `GEMINI_API_KEY` | *(required)* | Google Gemini API key |
| `GEMINI_MODEL` | `gemini-2.5-flash` | Gemini model ID supporting structured JSON output |
| `OCR_MODE` | `auto` | `auto` (native + OCR fallback), `always` (force Tesseract), or `off` |
| `TESSERACT_LANG` | `eng` | Tesseract language pack |
| `STORAGE_DIR` | `./storage` | Local directory for persisted raw PDFs |
| `FIXTURES_DIR` | `./fixtures` | Directory containing `documents.json`, `expected-fields.json`, and sample PDFs |
| `SEED_ON_STARTUP` | `true` | Automatically seed v1 of fixture documents on startup |
| `WORKER_CONCURRENCY` | `4` | Number of concurrent Tokio extraction worker tasks |
| `LEASE_TTL_SECS` | `120` | Lease timeout before an `extracting` job is reclaimed |
| `RECONCILE_INTERVAL_SECS` | `5` | Interval for the PostgreSQL -> Redis reconciler sweep |
| `VITE_API_URL` | `http://localhost:8080` | Backend base URL used by the React frontend |

---

## Project Structure

```text
doc-extractor/
├── .env.example
├── docker-compose.yml
├── README.md
├── fixtures/
│   ├── documents.json
│   ├── expected-fields.json
│   └── documents/
│       ├── invoice-001.pdf
│       ├── invoice-001.v2.pdf
│       ├── lease-excerpt-001.pdf
│       └── market-report-excerpt-001.pdf
├── backend/
│   ├── Cargo.toml
│   ├── Dockerfile
│   ├── migrations/
│   │   └── 20260101000001_init.sql
│   └── src/
│       ├── main.rs          # Server bootstrap, migrations, worker startup
│       ├── config.rs        # Env parsing & expected-fields.json loader
│       ├── error.rs         # Unified HTTP error mapping
│       ├── models.rs        # SQLx rows & API DTOs
│       ├── db.rs            # Pool init, progress aggregations & lineage queries
│       ├── queue.rs         # Redis FIFO queue & deduplication set
│       ├── ocr.rs           # Hybrid pdf-extract + pdftoppm/Tesseract LSTM OCR
│       ├── llm.rs           # Gemini REST client with strict responseSchema
│       ├── extractor.rs     # Verbatim hallucination defense & review carry-over
│       ├── worker.rs        # Concurrent workers & Postgres->Redis reconciler
│       ├── seed.rs          # Idempotent v1 fixture seeder
│       └── routes.rs        # Axum HTTP handlers
└── frontend/
    ├── Dockerfile
    ├── package.json
    └── src/
        ├── api.ts
        ├── types.ts
        ├── App.tsx
        └── components/
            ├── DocumentList.tsx
            ├── DocumentDetail.tsx
            ├── ProgressBar.tsx
            └── UploadModal.tsx
```

---

## What Was Cut for Time & Next Steps

- **Reviewer Authentication & Audit Log:** Currently operates as a single-reviewer workflow. Next steps include adding authentication, recording `reviewed_by` user IDs, and writing an append-only `review_events` table to track every approval/correction over time.
- **Native PDF Canvas Bounding-Box Highlighting:** Currently highlights verbatim evidence inside the extracted text pane. Next step is exporting word bounding boxes from Tesseract hOCR/TSV (or `pdf.js` text layers) to highlight quotes directly over the rendered PDF pages.
- **End-to-End Fault-Injection Test Suite:** Unit tests in `backend/src/extractor.rs` verify exact/line-wrapped quote matching and hallucination rejection (`cargo test`). Next step is adding Testcontainers integration tests that automatically execute `redis-cli FLUSHALL` and worker restarts mid-extraction.

---

## What Would Change at 10,000+ Documents

- **Object Storage for PDFs:** Move raw files off local disk (`STORAGE_DIR`) to content-addressed S3/GCS buckets keyed by `file_sha256` with presigned URLs, avoiding duplicate uploads and allowing stateless horizontal scaling of API and worker pods.
- **Query Optimization & Pagination:** Replace the per-document progress loop in `GET /documents` with a single aggregated lateral join (or materialized review counters updated via trigger), add cursor-based pagination, and index `title`/`doc_type`/`status` for fast filtering and search.
- **Decoupled Worker Pool & LLM Rate Limiting:** Split the Axum HTTP binary and the extraction worker binary so CPU-heavy OCR and LLM workers autoscale independently. Introduce a Redis token-bucket rate limiter to respect Gemini RPM/TPM quotas, exponential backoff with jitter for transient `429`/`503` responses, and a dead-letter state after max attempts.
- **Multi-Page Chunking & Context Routing:** For lengthy multi-page leases or reports, split documents page-by-page (storing page numbers alongside `parsed_text`), run page-level OCR in parallel, and pass bounded page windows to the LLM so token limits and latency stay predictable.
