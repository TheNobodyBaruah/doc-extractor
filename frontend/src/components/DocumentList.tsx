import React from "react";
import {
  AlertCircle,
  CheckCircle2,
  Clock,
  FileText,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { DocumentListItem } from "../types";
import { ProgressBar } from "./ProgressBar";
import { retryExtraction } from "../api";

interface Props {
  documents: DocumentListItem[];
  onSelect: (id: string) => void;
  onRefresh: () => void;
}

const StatusBadge: React.FC<{ status: DocumentListItem["status"] }> = ({
  status,
}) => {
  switch (status) {
    case "queued":
      return (
        <span className="inline-flex items-center gap-1 rounded-full bg-slate-100 px-2.5 py-0.5 text-xs font-medium text-slate-700">
          <Clock className="h-3.5 w-3.5" /> Queued
        </span>
      );
    case "extracting":
      return (
        <span className="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2.5 py-0.5 text-xs font-medium text-amber-800">
          <Loader2 className="h-3.5 w-3.5 animate-spin" /> Extracting
        </span>
      );
    case "extracted":
      return (
        <span className="inline-flex items-center gap-1 rounded-full bg-emerald-100 px-2.5 py-0.5 text-xs font-medium text-emerald-800">
          <CheckCircle2 className="h-3.5 w-3.5" /> Extracted
        </span>
      );
    case "failed":
      return (
        <span className="inline-flex items-center gap-1 rounded-full bg-rose-100 px-2.5 py-0.5 text-xs font-medium text-rose-800">
          <AlertCircle className="h-3.5 w-3.5" /> Failed
        </span>
      );
    default:
      return (
        <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-xs text-slate-600">
          {status}
        </span>
      );
  }
};

export const DocumentList: React.FC<Props> = ({
  documents,
  onSelect,
  onRefresh,
}) => {
  const handleRetry = async (e: React.MouseEvent, id: string) => {
    e.stopPropagation();
    await retryExtraction(id);
    onRefresh();
  };

  if (documents.length === 0) {
    return (
      <div className="rounded-xl border border-dashed border-slate-300 bg-white p-12 text-center">
        <FileText className="mx-auto h-10 w-10 text-slate-300" />
        <p className="mt-3 text-sm text-slate-500">
          No documents yet. Upload a PDF to begin.
        </p>
      </div>
    );
  }

  return (
    <div className="grid gap-4">
      {documents.map((doc) => (
        <div
          key={doc.id}
          onClick={() => onSelect(doc.id)}
          className="cursor-pointer rounded-xl border border-slate-200 bg-white p-5 shadow-sm transition hover:border-indigo-300 hover:shadow-md"
        >
          <div className="flex flex-wrap items-start justify-between gap-4">
            <div className="space-y-1">
              <div className="flex items-center gap-2">
                <h3 className="text-base font-semibold text-slate-900">
                  {doc.title}
                </h3>
                <span className="rounded bg-slate-100 px-2 py-0.5 text-xs font-mono text-slate-600">
                  v{doc.current_version}
                </span>
                <span className="rounded bg-indigo-50 px-2 py-0.5 text-xs font-medium uppercase text-indigo-700">
                  {doc.doc_type.replace("_", " ")}
                </span>
              </div>
              <p className="text-xs text-slate-400 font-mono">{doc.id}</p>
            </div>

            <div className="flex items-center gap-2">
              <StatusBadge status={doc.status} />
              {doc.status === "failed" && (
                <button
                  onClick={(e) => handleRetry(e, doc.id)}
                  className="inline-flex items-center gap-1 rounded-lg bg-rose-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-rose-700"
                >
                  <RefreshCw className="h-3.5 w-3.5" /> Retry
                </button>
              )}
            </div>
          </div>

          {doc.error_message && (
            <p className="mt-3 rounded-lg bg-rose-50 px-3 py-2 text-xs text-rose-700">
              {doc.error_message}
            </p>
          )}

          <div className="mt-4">
            <ProgressBar progress={doc.progress} />
          </div>
        </div>
      ))}
    </div>
  );
};
