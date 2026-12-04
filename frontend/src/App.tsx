import React, { useEffect, useState } from "react";
import { FileSearch, Plus, RefreshCw } from "lucide-react";
import { DocumentListItem } from "./types";
import { listDocuments } from "./api";
import { DocumentList } from "./components/DocumentList";
import { DocumentDetail } from "./components/DocumentDetail";
import { UploadModal } from "./components/UploadModal";

export default function App() {
  const [documents, setDocuments] = useState<DocumentListItem[]>([]);
  const [selectedDocId, setSelectedDocId] = useState<string | null>(null);
  const [showUpload, setShowUpload] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const fetchDocs = async () => {
    try {
      const data = await listDocuments();
      setDocuments(data);
      setError(null);
    } catch (err: any) {
      setError(err.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    fetchDocs();
  }, []);

  // Poll every 2s if any document is actively queued/extracting, otherwise every 10s
  useEffect(() => {
    if (selectedDocId) return;
    const hasActive = documents.some(
      (d) => d.status === "queued" || d.status === "extracting",
    );
    const timer = setInterval(fetchDocs, hasActive ? 2000 : 10000);
    return () => clearInterval(timer);
  }, [documents, selectedDocId]);

  return (
    <div className="min-h-screen bg-slate-50">
      <header className="border-b bg-white">
        <div className="mx-auto flex max-w-6xl items-center justify-between px-4 py-4">
          <div
            onClick={() => {
              setSelectedDocId(null);
              fetchDocs();
            }}
            className="flex cursor-pointer items-center gap-2.5"
          >
            <div className="rounded-lg bg-indigo-600 p-2 text-white">
              <FileSearch className="h-5 w-5" />
            </div>
            <div>
              <h1 className="text-lg font-bold leading-tight text-slate-900">
                DocReview
              </h1>
              <p className="text-xs text-slate-500">
                Rust/Axum + OCR + Gemini Verified Extraction
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            {!selectedDocId && (
              <button
                onClick={fetchDocs}
                className="inline-flex items-center gap-1.5 rounded-lg border bg-white px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
              >
                <RefreshCw className="h-4 w-4" /> Refresh
              </button>
            )}
            <button
              onClick={() => setShowUpload(true)}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-2 text-sm font-medium text-white hover:bg-indigo-700"
            >
              <Plus className="h-4 w-4" /> Upload PDF
            </button>
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-6xl px-4 py-8">
        {error && (
          <div className="mb-4 rounded-lg border border-rose-200 bg-rose-50 p-3 text-sm text-rose-700">
            API Error: {error}
          </div>
        )}

        {selectedDocId ? (
          <DocumentDetail
            documentId={selectedDocId}
            onBack={() => {
              setSelectedDocId(null);
              fetchDocs();
            }}
          />
        ) : loading ? (
          <p className="py-12 text-center text-sm text-slate-500">
            Loading documents...
          </p>
        ) : (
          <DocumentList
            documents={documents}
            onSelect={(id) => setSelectedDocId(id)}
            onRefresh={fetchDocs}
          />
        )}
      </main>

      {showUpload && (
        <UploadModal
          onClose={() => setShowUpload(false)}
          onUploaded={(id) => {
            setShowUpload(false);
            setSelectedDocId(id);
            fetchDocs();
          }}
        />
      )}
    </div>
  );
}
