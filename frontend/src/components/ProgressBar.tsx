import React from "react";
import { ProgressCounts } from "../types";

export const ProgressBar: React.FC<{ progress: ProgressCounts }> = ({
  progress,
}) => {
  const total = progress.total || 0;
  if (total === 0) {
    return <span className="text-xs text-slate-400">No fields yet</span>;
  }

  const reviewed = progress.approved + progress.corrected;
  const approvedPct = (progress.approved / total) * 100;
  const correctedPct = (progress.corrected / total) * 100;

  return (
    <div className="space-y-1.5">
      <div className="flex items-center justify-between text-xs">
        <span className="font-medium text-slate-700">
          {reviewed}/{total} reviewed
        </span>
        <div className="flex items-center gap-2 text-slate-500">
          {progress.pending > 0 && (
            <span className="font-semibold text-amber-600">
              {progress.pending} pending
            </span>
          )}
          {progress.carried_over > 0 && (
            <span className="text-indigo-600">
              {progress.carried_over} carried over
            </span>
          )}
          {progress.gaps > 0 && (
            <span className="text-rose-600">
              {progress.gaps} gap{progress.gaps > 1 ? "s" : ""}
            </span>
          )}
        </div>
      </div>
      <div className="h-2 w-full overflow-hidden rounded-full bg-slate-200 flex">
        <div
          className="bg-emerald-500 transition-all"
          style={{ width: `${approvedPct}%` }}
          title={`Approved: ${progress.approved}`}
        />
        <div
          className="bg-blue-500 transition-all"
          style={{ width: `${correctedPct}%` }}
          title={`Corrected: ${progress.corrected}`}
        />
      </div>
    </div>
  );
};
