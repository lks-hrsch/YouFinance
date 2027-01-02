"use client";

import { Trash2 } from "lucide-react";
import { useState } from "react";
import { DateField } from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import { Button } from "@/components/ui/button";
import { lastDayOfMonth, today } from "@/lib/format";
import { callTool } from "@/lib/tools";
import { type Day, EntryKind } from "@/models/typeshare_definitions";

interface EndOrDeleteProps {
  id: number;
  name: string;
  onDone: () => void;
  validFrom?: Day;
  validTo?: Day;
}

/** The end of this month, but not before the first day and not after the last one. */
function usualLastDay(validFrom?: Day, validTo?: Day): Day {
  const now = today();
  const end = lastDayOfMonth((validFrom > now ? validFrom : now).slice(0, 7));
  return validTo < end ? validTo : end;
}

/** Most costs end; only what was entered by mistake should vanish from past months, too. */
export default function EndOrDelete({
  id,
  name,
  onDone,
  validFrom,
  validTo,
}: EndOrDeleteProps) {
  const [asking, setAsking] = useState(false);
  const [forGood, setForGood] = useState(false);
  const [lastDay, setLastDay] = useState<Day | undefined>(() =>
    usualLastDay(validFrom, validTo)
  );

  const remove = async () => {
    await (forGood
      ? callTool("delete_entry", { id, kind: EntryKind.BudgetItem })
      : callTool("set_budget_item", { id, valid_to: lastDay }));
    onDone();
  };

  return (
    <>
      <Button
        className="text-critical-text hover:text-critical-text"
        onClick={() => setAsking(true)}
        type="button"
        variant="ghost"
      >
        <Trash2 aria-hidden />
        End or delete
      </Button>
      {asking && (
        <FormDialog
          className="sm:max-w-md"
          onClose={() => setAsking(false)}
          onSubmit={remove}
          submit={forGood ? "Delete for good" : "End it"}
          title={`End or delete ${name}?`}
          variant={forGood ? "destructive" : "default"}
        >
          <label className="flex items-start gap-2 text-sm">
            <input
              checked={!forGood}
              className="mt-1 accent-primary"
              name="end-or-delete"
              onChange={() => setForGood(false)}
              type="radio"
            />
            <span>
              <span className="font-medium">It ends</span>
              <span className="block text-muted-foreground">
                Past months keep it, later ones do not have it any more. Price
                changes after the last day are removed, too.
              </span>
            </span>
          </label>
          {!forGood && (
            <DateField
              className="ml-6 w-44"
              label="Last day"
              onChange={setLastDay}
              required
              value={lastDay}
            />
          )}
          <label className="flex items-start gap-2 text-sm">
            <input
              checked={forGood}
              className="mt-1 accent-primary"
              name="end-or-delete"
              onChange={() => setForGood(true)}
              type="radio"
            />
            <span>
              <span className="font-medium">It was entered by mistake</span>
              <span className="block text-muted-foreground">
                {validFrom
                  ? "If this is a later price, only the change is undone: the price before applies again. Otherwise the whole item is deleted for good, also from past months and with its later prices."
                  : "Deletes it for good, also from past months and with its later prices."}
              </span>
            </span>
          </label>
        </FormDialog>
      )}
    </>
  );
}
