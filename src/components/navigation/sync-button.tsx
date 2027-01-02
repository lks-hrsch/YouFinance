"use client";

import { invoke } from "@tauri-apps/api/core";
import { RefreshCw, TriangleAlert } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { errorText } from "@/lib/tools";
import { cn } from "@/lib/utils";

/** Fetches new transactions of all connected accounts. */
export default function SyncButton() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();

  const sync = async () => {
    setBusy(true);
    setError(undefined);
    try {
      await invoke("sync_all_accounts");
      window.location.reload();
    } catch (failure) {
      setError(errorText(failure));
      setBusy(false);
    }
  };

  return (
    <div className="flex items-center gap-2">
      {error && (
        <span
          className="flex max-w-64 items-center gap-1 text-critical-text text-xs"
          role="alert"
          title={error}
        >
          <TriangleAlert aria-hidden className="size-3.5 shrink-0" />
          <span className="truncate">Sync failed: {error}</span>
        </span>
      )}
      <Button
        disabled={busy}
        onClick={sync}
        size="sm"
        title="Fetch new transactions of all connected accounts"
        variant="ghost"
      >
        <RefreshCw aria-hidden className={cn(busy && "animate-spin")} />
        {busy ? "Syncing …" : "Sync"}
      </Button>
    </div>
  );
}
