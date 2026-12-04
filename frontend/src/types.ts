export type DocType = "invoice" | "lease" | "market_report";
export type ExtractionStatus =
  "queued" | "extracting" | "extracted" | "failed" | "superseded";
export type ReviewStatus = "pending" | "approved" | "corrected";

export interface ProgressCounts {
  document_id: string;
  version: number;
  total: number;
  pending: number;
  approved: number;
  corrected: number;
  carried_over: number;
  gaps: number;
}

export interface DocumentListItem {
  id: string;
  doc_type: DocType;
  title: string;
  current_version: number;
  status: ExtractionStatus;
  error_message: string | null;
  progress: ProgressCounts;
  updated_at: string;
}

export interface PreviousValueSnapshot {
  id: string;
  version: number;
  extracted_value: string | null;
  corrected_value: string | null;
  review_status: ReviewStatus;
  review_note: string | null;
  evidence_quote: string | null;
  is_gap: boolean;
}

export interface ExtractedValue {
  id: string;
  field_name: string;
  field_type: string;
  extracted_value: string | null;
  effective_value: string | null;
  evidence_quote: string | null;
  is_gap: boolean;
  gap_reason: string | null;
  review_status: ReviewStatus;
  corrected_value: string | null;
  review_note: string | null;
  reviewed_at: string | null;
  carried_over: boolean;
  previous_value: PreviousValueSnapshot | null;
}

export interface VersionSummary {
  id: string;
  version: number;
  status: ExtractionStatus;
  ocr_engine: string | null;
  error_message: string | null;
  attempt_count: number;
  created_at: string;
}

export interface DocumentDetail {
  id: string;
  doc_type: DocType;
  title: string;
  current_version: number;
  selected_version: number;
  version_id: string;
  status: ExtractionStatus;
  ocr_engine: string | null;
  error_message: string | null;
  attempt_count: number;
  parsed_text: string | null;
  values: ExtractedValue[];
  progress: ProgressCounts;
  versions: VersionSummary[];
  updated_at: string;
}
