# DocReview — Rust/Axum + OCR + Gemini Verified Document Extraction

## Quick Start & What to Click First

1. Place the 4 provided PDFs (`invoice-001.pdf`, `invoice-001.v2.pdf`, `lease-excerpt-001.pdf`, `market-report-excerpt-001.pdf`), `documents.json`, and `expected-fields.json` into `./fixtures/`.
2. Create `.env` from `.env.example` and set your `GEMINI_API_KEY`:

   ```bash
   cp .env.example .env
   ```
