"use client";

import { Upload } from "lucide-react";
import { useRef, useState } from "react";
import FormDialog from "@/components/shared/form-dialog";
import { ErrorNote } from "@/components/shared/states";
import { Button } from "@/components/ui/button";
import { plain } from "@/lib/format";
import { callTool, errorText } from "@/lib/tools";
import type { ImportSummary } from "@/models/typeshare_definitions";

interface Checked {
  file: string;
  plan: unknown;
  summary: ImportSummary;
}

async function check(file: File): Promise<Checked> {
  let plan: unknown;
  try {
    plan = JSON.parse(await file.text());
  } catch {
    throw new Error(`${file.name} is not a plan file: it is not valid JSON.`);
  }
  const summary = await callTool("import_plan", { dry_run: true, plan });
  return { file: file.name, plan, summary };
}

/** Checks a plan file first and imports it once the user has seen what is in it. */
export default function ImportPlan() {
  const input = useRef<HTMLInputElement>(null);
  const [checked, setChecked] = useState<Checked>();
  const [error, setError] = useState<string>();

  const choose = async (file?: File) => {
    setError(undefined);
    if (!file) {
      return;
    }
    try {
      setChecked(await check(file));
    } catch (failure) {
      setError(errorText(failure));
    }
  };

  return (
    <div className="space-y-3">
      <Button onClick={() => input.current.click()}>
        <Upload aria-hidden />
        Import plan file …
      </Button>
      <input
        accept=".json,application/json"
        aria-label="Plan file"
        className="hidden"
        onChange={(event) => {
          choose(event.target.files[0]);
          // the same file can be chosen again after it was corrected
          event.target.value = "";
        }}
        ref={input}
        type="file"
      />
      {error && <ErrorNote message={error} />}
      {checked && (
        <FormDialog
          className="sm:max-w-md"
          description={`${checked.file} is a valid plan. Nothing has been changed yet.`}
          onClose={() => setChecked(undefined)}
          onSubmit={() => callTool("import_plan", { plan: checked.plan })}
          submit="Import"
          title="Import this plan?"
        >
          <dl className="grid grid-cols-[1fr_auto] gap-y-1 text-sm">
            {checked.summary.imported.map(({ count, what }) => (
              <div className="contents" key={what}>
                <dt className="first-letter:uppercase">
                  {what.replaceAll("_", " ")}
                </dt>
                <dd className="text-right font-medium tabular-nums">
                  {plain(count)}
                </dd>
              </div>
            ))}
          </dl>
          <p className="text-muted-foreground text-sm">
            Every list in the file replaces the stored one. Accounts are updated
            by name, and accounts that are not in the file stay.
          </p>
        </FormDialog>
      )}
    </div>
  );
}
