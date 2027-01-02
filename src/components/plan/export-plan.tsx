"use client";

import { downloadDir, join } from "@tauri-apps/api/path";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Download } from "lucide-react";
import { useState } from "react";
import { CheckField } from "@/components/shared/fields";
import { ErrorNote } from "@/components/shared/states";
import Status from "@/components/shared/status";
import { Button } from "@/components/ui/button";
import { today } from "@/lib/format";
import { callTool, errorText } from "@/lib/tools";

/** The time keeps a second export on the same day from failing: existing files are never overwritten. */
function fileName() {
  const time = new Date().toTimeString().slice(0, 8).replaceAll(":", "");
  return `youfinance-plan-${today()}-${time}.json`;
}

export default function ExportPlan() {
  const [withHoldings, setWithHoldings] = useState(false);
  const [path, setPath] = useState<string>();
  const [error, setError] = useState<string>();

  const save = async () => {
    setError(undefined);
    setPath(undefined);
    try {
      const file = await join(await downloadDir(), fileName());
      await callTool("export_plan", {
        path: file,
        with_holdings: withHoldings,
      });
      setPath(file);
    } catch (failure) {
      setError(errorText(failure));
    }
  };

  return (
    <div className="space-y-3">
      <CheckField
        hint="Makes the file large. Needed for a full backup."
        label="With the holdings of all funds"
        onChange={setWithHoldings}
        value={withHoldings}
      />
      <Button onClick={save} variant="outline">
        <Download aria-hidden />
        Save to Downloads
      </Button>
      {error && <ErrorNote message={error} />}
      {path && (
        <Status className="text-sm" state="good">
          <span className="break-all">Saved as {path}</span>{" "}
          <button
            className="rounded-sm underline underline-offset-4 outline-none focus-visible:ring-2 focus-visible:ring-ring"
            onClick={() => revealItemInDir(path)}
            type="button"
          >
            Show file
          </button>
        </Status>
      )}
    </div>
  );
}
