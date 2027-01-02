"use client";

import { Trash2 } from "lucide-react";
import { type ReactNode, useState } from "react";
import { Button } from "@/components/ui/button";
import { callTool } from "@/lib/tools";
import type { Day, EntryKind } from "@/models/typeshare_definitions";
import FormDialog from "./form-dialog";

interface DeleteButtonProps {
  /** Only the icon, for a list */
  compact?: boolean;
  /** What goes away with the entry */
  consequence: ReactNode;
  /** Only for a balance: its day */
  date?: Day;
  id: number;
  kind: `${EntryKind}`;
  name: string;
  onDeleted?: () => void;
}

/** Deletes an entry after asking once. */
export default function DeleteButton({
  compact = false,
  consequence,
  date,
  id,
  kind,
  name,
  onDeleted,
}: DeleteButtonProps) {
  const [asking, setAsking] = useState(false);
  return (
    <>
      <Button
        aria-label={compact ? `Delete ${name}` : undefined}
        className={
          compact
            ? "text-muted-foreground hover:text-critical-text"
            : "text-critical-text hover:text-critical-text"
        }
        onClick={() => setAsking(true)}
        size={compact ? "icon-xs" : "default"}
        type="button"
        variant="ghost"
      >
        <Trash2 aria-hidden />
        {!compact && "Delete"}
      </Button>
      {asking && (
        <FormDialog
          className="sm:max-w-md"
          description={consequence}
          onClose={() => setAsking(false)}
          onSubmit={async () => {
            await callTool("delete_entry", {
              date,
              id,
              kind: kind as EntryKind,
            });
            onDeleted?.();
          }}
          submit="Delete"
          title={`Delete ${name}?`}
          variant="destructive"
        />
      )}
    </>
  );
}
