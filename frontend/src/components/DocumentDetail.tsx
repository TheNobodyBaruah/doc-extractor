import React, { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  ArrowLeft,
  Check,
  Edit3,
  History,
  Loader2,
  RefreshCw,
  Upload,
} from "lucide-react";
import { DocumentDetail as DocDetailType, ExtractedValue } from "../types";
import {
  getDocument,
  retryExtraction,
  submitReview,
  uploadNewVersion,
} from "../api";
import { ProgressBar } from "./ProgressBar";

interface Props {
  documentId: string;
  onBack: () => void;
}

export const DocumentDetail: React.FC<Props> = ({ documentId, onBack }) => {
  const [doc, setDoc] = useState<DocDetailType | null>(null);
  const [selectedVersion, setSelectedVersion] = useState<number | undefined>(
    undefined,
  );
  const [activeQuote, setActiveQuote] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editValue, setEditValue] = useState("");
  const [editNote, setEditNote] = useState("");
  const [busyId, setBusyId] = useState<string | null>(null);
  const [uploadingVersion, setUploadingVersion] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const load = async (ver?: number) => {
    try {
      const data = await getDocument(documentId, ver ?? selectedVersion);
      setDoc(data);
      setError(null);
    } catch (err: any) {
      setError(err.message);
    }
  };

  useEffect(() => {
    load(selectedVersion);
  }, [documentId, selectedVersion]);

  // Adaptive polling: 2s while queued/extracting, off once settled
  useEffect(() => {
    if (!doc) return;
    if (doc.status !== "queued" && doc.status !== "extracting") return;

    const timer = setInterval(() => {
      load(selectedVersion);
    }, 2000);
    return () => clearInterval(timer);
  }, [doc?.status, selectedVersion]);

  const handleApprove = async (val: ExtractedValue) => {
    setBusyId(val.id);
    try {
      await submitReview(val.id, "approve");
      await load(selectedVersion);
    } finally {
      setBusyId(null);
    }
  };

  const startCorrect = (val: ExtractedValue) => {
    setEditingId(val.id);
    setEditValue(val.corrected_value ?? val.extracted_value ?? "");
    setEditNote(val.review_note ?? "");
  };

  const handleCorrectSubmit = async (val: ExtractedValue) => {
    if (!editValue.trim()) return;
    setBusyId(val.id);
    try {
      await submitReview(val.id, "correct", editValue, editNote);
      setEditingId(null);
      await load(selectedVersion);
    } finally {
      setBusyId(null);
    }
  };

  const handleNewVersionUpload = async (
    e: React.ChangeEvent<HTMLInputElement>,
  ) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setUploadingVersion(true);
    try {
      const res = await uploadNewVersion(documentId, file);
      setSelectedVersion(res.version);
      await load(res.version);
    } catch (err: any) {
      setError(err.message);
    } finally {
      setUploadingVersion(false);
      if (fileInputRef.current) fileInputRef.current.value = "";
    }
  };

  const renderHighlightedText = (text: string, quote: string | null) => {
    if (!quote) return text;
    const idx = text.indexOf(quote);
    if (idx === -1) return text;
    return (
      <>
        {text.slice(0, idx)}
        <mark className="rounded bg-yellow-300 px-0.5 text-slate-900 font-medium">
          {text.slice(idx, idx + quote.length)}
        </mark>
        {text.slice(idx + quote.length)}
      </>
    );
  };

  if (!doc) {
    return (
      <div className="flex items-center justify-center py-20 text-slate-500">
        <Loader2 className="mr-2 h-5 w-5 animate-spin" /> Loading document...
      </div>
    );
  }

  const isLatest = doc.selected_version === doc.current_version;

  return (
    <div className="space-y-6">
      {/* Top Bar */}
      <div className="flex flex-wrap items-center justify-between gap-4 rounded-xl border bg-white p-5 shadow-sm">
        <div className="space-y-1">
          <button
            onClick={onBack}
            className="inline-flex items-center gap-1 text-xs font-medium text-indigo-600 hover:underline"
          >
            <ArrowLeft className="h-3.5 w-3.5" /> All Documents
          </button>
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-xl font-bold text-slate-900">{doc.title}</h2>
            <span className="rounded bg-indigo-50 px-2 py-0.5 text-xs font-medium uppercase text-indigo-700">
              {doc.doc_type.replace("_", " ")}
            </span>
            {doc.ocr_engine && (
              <span className="rounded bg-slate-100 px-2 py-0.5 text-xs font-mono text-slate-600">
                parser: {doc.ocr_engine}
              </span>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-3">
          {/* Version selector — historical versions always remain queryable */}
          <div className="flex items-center gap-1.5">
            <History className="h-4 w-4 text-slate-400" />
            <select
              value={doc.selected_version}
              onChange={(e) => setSelectedVersion(Number(e.target.value))}
              className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium"
            >
              {doc.versions.map((v) => (
                <option key={v.id} value={v.version}>
                  v{v.version} ({v.status})
                  {v.version === doc.current_version ? " — latest" : ""}
                </option>
              ))}
            </select>
          </div>

          {/* Upload revised version */}
          <input
            ref={fileInputRef}
            type="file"
            accept="application/pdf"
            className="hidden"
            onChange={handleNewVersionUpload}
          />
          <button
            onClick={() => fileInputRef.current?.click()}
            disabled={uploadingVersion}
            className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
          >
            <Upload className="h-4 w-4" />
            {uploadingVersion ? "Uploading..." : "Upload New Version"}
          </button>
        </div>
      </div>

      {error && (
        <div className="rounded-lg border border-rose-200 bg-rose-50 p-3 text-sm text-rose-700">
          {error}
        </div>
      )}

      {!isLatest && (
        <div className="rounded-lg border border-amber-200 bg-amber-50 px-4 py-2.5 text-sm text-amber-800">
          Viewing historical <strong>version {doc.selected_version}</strong>.
          Latest version is <strong>v{doc.current_version}</strong>.
        </div>
      )}

      {/* Extraction State Banner */}
      {(doc.status === "queued" || doc.status === "extracting") && (
        <div className="flex items-center gap-3 rounded-xl border border-amber-200 bg-amber-50 p-5 text-amber-900">
          <Loader2 className="h-5 w-5 animate-spin" />
          <div>
            <p className="font-semibold">
              {doc.status === "queued"
                ? "Queued for extraction..."
                : "Running PDF/OCR & Gemini extraction..."}
            </p>
            <p className="text-xs text-amber-700">
              This page updates automatically as soon as results are verified.
            </p>
          </div>
        </div>
      )}

      {doc.status === "failed" && (
        <div className="flex items-center justify-between gap-4 rounded-xl border border-rose-200 bg-rose-50 p-5 text-rose-900">
          <div>
            <p className="font-semibold">
              Extraction failed (attempt #{doc.attempt_count})
            </p>
            <p className="mt-1 text-sm text-rose-700">{doc.error_message}</p>
          </div>
          <button
            onClick={async () => {
              await retryExtraction(doc.id, doc.selected_version);
              await load(doc.selected_version);
            }}
            className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-4 py-2 text-sm font-medium text-white hover:bg-rose-700"
          >
            <RefreshCw className="h-4 w-4" /> Retry Extraction
          </button>
        </div>
      )}

      {doc.status === "extracted" && (
        <div className="rounded-xl border bg-white p-4 shadow-sm">
          <ProgressBar progress={doc.progress} />
        </div>
      )}

      {/* Main Two-Column Review Workspace */}
      {doc.status === "extracted" && (
        <div className="grid grid-cols-1 gap-6 lg:grid-cols-12">
          {/* Left: Extracted Fields */}
          <div className="space-y-4 lg:col-span-7">
            {doc.values.map((val) => {
              const needsAttention = val.review_status === "pending";
              const isChanged = Boolean(val.previous_value);

              return (
                <div
                  key={val.id}
                  onMouseEnter={() => setActiveQuote(val.evidence_quote)}
                  onClick={() => setActiveQuote(val.evidence_quote)}
                  className={`rounded-xl border bg-white p-4 shadow-sm transition ${
                    needsAttention
                      ? "border-amber-300 ring-1 ring-amber-200"
                      : "border-slate-200"
                  }`}
                >
                  {/* Header row */}
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <span className="font-mono text-sm font-semibold text-slate-800">
                        {val.field_name}
                      </span>
                      <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[11px] text-slate-500">
                        {val.field_type}
                      </span>
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5">
                      {val.carried_over && (
                        <span className="rounded-full bg-indigo-100 px-2.5 py-0.5 text-xs font-medium text-indigo-800">
                          Carried Over
                        </span>
                      )}
                      {isChanged && (
                        <span className="rounded-full bg-orange-100 px-2.5 py-0.5 text-xs font-semibold text-orange-800">
                          Changed in v{doc.selected_version}
                        </span>
                      )}
                      {val.is_gap && (
                        <span className="inline-flex items-center gap-1 rounded-full bg-rose-100 px-2.5 py-0.5 text-xs font-medium text-rose-800">
                          <AlertTriangle className="h-3 w-3" /> Gap
                        </span>
                      )}
                      {val.review_status === "pending" && (
                        <span className="rounded-full bg-amber-100 px-2.5 py-0.5 text-xs font-semibold text-amber-800">
                          Needs Review
                        </span>
                      )}
                      {val.review_status === "approved" && (
                        <span className="rounded-full bg-emerald-100 px-2.5 py-0.5 text-xs font-medium text-emerald-800">
                          Approved
                        </span>
                      )}
                      {val.review_status === "corrected" && (
                        <span className="rounded-full bg-blue-100 px-2.5 py-0.5 text-xs font-medium text-blue-800">
                          Corrected
                        </span>
                      )}
                    </div>
                  </div>

                  {/* Extracted / Effective Value */}
                  <div className="mt-3">
                    {val.is_gap && val.review_status !== "corrected" ? (
                      <div className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-800">
                        <span className="font-semibold">
                          No value extracted:{" "}
                        </span>
                        {val.gap_reason || "Not present in document"}
                      </div>
                    ) : (
                      <div className="space-y-1">
                        <div className="flex flex-wrap items-baseline gap-2">
                          <span className="text-lg font-bold text-slate-900">
                            {val.effective_value}
                          </span>
                          {val.review_status === "corrected" &&
                            val.extracted_value && (
                              <span className="text-xs text-slate-400 line-through">
                                LLM: {val.extracted_value}
                              </span>
                            )}
                        </div>
                        {val.is_gap && val.review_status === "corrected" && (
                          <div className="text-xs text-amber-700">
                            Manually entered (originally missing from extraction)
                          </div>
                        )}
                      </div>
                    )}

                    {val.review_note && (
                      <p className="mt-1.5 text-xs italic text-slate-600">
                        Note: {val.review_note}
                      </p>
                    )}
                  </div>

                  {/* Verified Source Evidence */}
                  {val.evidence_quote && (
                    <div className="mt-3 rounded-lg border-l-4 border-indigo-400 bg-slate-50 px-3 py-2">
                      <p className="text-[11px] font-semibold uppercase tracking-wide text-slate-400">
                        Verified Source Quote (hover/click to highlight)
                      </p>
                      <p className="mt-0.5 whitespace-pre-wrap font-mono text-xs text-slate-700">
                        "{val.evidence_quote}"
                      </p>
                    </div>
                  )}

                  {/* Previous Version Diff Box (shown when evidence changed across versions) */}
                  {val.previous_value && (
                    <div className="mt-3 rounded-lg border border-orange-200 bg-orange-50/70 px-3 py-2 text-xs text-orange-950">
                      <p className="font-semibold text-orange-800">
                        Previous (v{val.previous_value.version}) —{" "}
                        {val.previous_value.review_status}
                      </p>
                      <p className="mt-0.5">
                        Value:{" "}
                        <span className="font-mono font-semibold">
                          {val.previous_value.corrected_value ??
                            val.previous_value.extracted_value ??
                            "(gap)"}
                        </span>
                      </p>
                      {val.previous_value.evidence_quote && (
                        <p className="mt-0.5 text-orange-800/80">
                          Prior quote: "{val.previous_value.evidence_quote}"
                        </p>
                      )}
                      {val.previous_value.review_note && (
                        <p className="mt-0.5 italic">
                          Prior note: {val.previous_value.review_note}
                        </p>
                      )}
                    </div>
                  )}

                  {/* Inline Correction Editor OR Action Buttons */}
                  {editingId === val.id ? (
                    <div className="mt-4 space-y-2 rounded-lg border border-blue-200 bg-blue-50/50 p-3">
                      <input
                        type="text"
                        value={editValue}
                        onChange={(e) => setEditValue(e.target.value)}
                        placeholder="Corrected value"
                        className="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 text-sm"
                      />
                      <input
                        type="text"
                        value={editNote}
                        onChange={(e) => setEditNote(e.target.value)}
                        placeholder="Optional reviewer note"
                        className="w-full rounded border border-slate-300 bg-white px-2.5 py-1.5 text-sm"
                      />
                      <div className="flex justify-end gap-2">
                        <button
                          onClick={() => setEditingId(null)}
                          className="rounded border bg-white px-3 py-1 text-xs font-medium text-slate-600"
                        >
                          Cancel
                        </button>
                        <button
                          onClick={() => handleCorrectSubmit(val)}
                          disabled={busyId === val.id || !editValue.trim()}
                          className="rounded bg-blue-600 px-3 py-1 text-xs font-medium text-white hover:bg-blue-700 disabled:opacity-50"
                        >
                          Save Correction
                        </button>
                      </div>
                    </div>
                  ) : (
                    <div className="mt-4 flex items-center gap-2">
                      <button
                        onClick={() => handleApprove(val)}
                        disabled={busyId === val.id}
                        className="inline-flex items-center gap-1 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-700 disabled:opacity-50"
                      >
                        <Check className="h-3.5 w-3.5" />
                        {val.is_gap ? "Confirm Gap" : "Approve"}
                      </button>
                      <button
                        onClick={() => startCorrect(val)}
                        disabled={busyId === val.id}
                        className="inline-flex items-center gap-1 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
                      >
                        <Edit3 className="h-3.5 w-3.5" />
                        {val.is_gap && val.review_status !== "corrected"
                          ? "Enter Value"
                          : "Edit Value"}
                      </button>
                    </div>
                  )}
                </div>
              );
            })}
          </div>

          {/* Right: Full Parsed Document Text with Live Quote Highlighting */}
          <div className="lg:col-span-5">
            <div className="sticky top-6 rounded-xl border bg-white p-4 shadow-sm">
              <div className="flex items-center justify-between border-b pb-2">
                <h3 className="text-sm font-semibold text-slate-800">
                  Document Text (v{doc.selected_version})
                </h3>
                {activeQuote && (
                  <button
                    onClick={() => setActiveQuote(null)}
                    className="text-xs text-indigo-600 hover:underline"
                  >
                    Clear highlight
                  </button>
                )}
              </div>
              <pre className="mt-3 max-h-[75vh] overflow-y-auto whitespace-pre-wrap rounded-lg bg-slate-50 p-3 font-mono text-xs leading-relaxed text-slate-800">
                {doc.parsed_text
                  ? renderHighlightedText(doc.parsed_text, activeQuote)
                  : "Parsed text not yet available."}
              </pre>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
