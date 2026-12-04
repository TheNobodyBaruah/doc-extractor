import {
  DocType,
  DocumentDetail,
  DocumentListItem,
  ExtractedValue,
} from "./types";

const API_BASE = import.meta.env.VITE_API_URL || "http://localhost:8080";

async function handleResponse<T>(res: Response): Promise<T> {
  if (!res.ok) {
    const err = await res.json().catch(() => ({ error: res.statusText }));
    throw new Error(err.error || `Request failed (${res.status})`);
  }
  return res.json();
}

export async function listDocuments(): Promise<DocumentListItem[]> {
  const res = await fetch(`${API_BASE}/documents`);
  return handleResponse(res);
}

export async function getDocument(
  id: string,
  version?: number,
): Promise<DocumentDetail> {
  const url = version
    ? `${API_BASE}/documents/${encodeURIComponent(id)}?version=${version}`
    : `${API_BASE}/documents/${encodeURIComponent(id)}`;
  const res = await fetch(url);
  return handleResponse(res);
}

export async function uploadDocument(
  type: DocType,
  file: File,
  title?: string,
): Promise<{ id: string; version: number; status: string }> {
  const form = new FormData();
  form.append("type", type);
  if (title?.trim()) form.append("title", title.trim());
  form.append("file", file);

  const res = await fetch(`${API_BASE}/documents`, {
    method: "POST",
    body: form,
  });
  return handleResponse(res);
}

export async function uploadNewVersion(
  documentId: string,
  file: File,
): Promise<{ id: string; version: number; status: string }> {
  const form = new FormData();
  form.append("file", file);

  const res = await fetch(
    `${API_BASE}/documents/${encodeURIComponent(documentId)}/versions`,
    {
      method: "POST",
      body: form,
    },
  );
  return handleResponse(res);
}

export async function retryExtraction(
  documentId: string,
  version?: number,
): Promise<void> {
  const url = version
    ? `${API_BASE}/documents/${encodeURIComponent(documentId)}/retry?version=${version}`
    : `${API_BASE}/documents/${encodeURIComponent(documentId)}/retry`;
  const res = await fetch(url, { method: "POST" });
  await handleResponse(res);
}

export async function submitReview(
  valueId: string,
  action: "approve" | "correct",
  correctedValue?: string,
  note?: string,
): Promise<ExtractedValue> {
  const res = await fetch(
    `${API_BASE}/values/${encodeURIComponent(valueId)}/review`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        action,
        corrected_value: correctedValue ?? null,
        note: note ?? null,
      }),
    },
  );
  return handleResponse(res);
}
