"use client";

import { Plus } from "lucide-react";
import { useState } from "react";
import DeleteButton from "@/components/shared/delete-button";
import {
  AmountField,
  DateField,
  NumberField,
  TextField,
} from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import LinkButton from "@/components/shared/link-button";
import Meter from "@/components/shared/meter";
import Panel from "@/components/shared/panel";
import { Empty, Loaded } from "@/components/shared/states";
import { Button } from "@/components/ui/button";
import { NativeSelect } from "@/components/ui/native-select";
import { changes } from "@/lib/changes";
import { date, euro, today } from "@/lib/format";
import { callTool, sameName, useTool } from "@/lib/tools";
import type {
  TaxAllowance as Allowance,
  TaxAllowanceLine,
  TaxesView,
} from "@/models/typeshare_definitions";
import TaxSummary from "./tax-summary";

/** Saver's allowance per bank: what was granted, what is used. */
export default function TaxAllowance() {
  const [year, setYear] = useState<number>();
  const taxes = useTool("taxes", { year });
  const [editing, setEditing] = useState<TaxAllowanceLine | "new">();
  const shown = taxes.data;
  return (
    <Panel
      actions={
        <>
          {shown && shown.years.length > 0 && (
            <div className="w-24">
              <NativeSelect
                aria-label="Year"
                className="h-8"
                onChange={(event) => setYear(Number(event.target.value))}
                value={shown.year}
              >
                {yearsOf(shown).map((option) => (
                  <option key={option}>{option}</option>
                ))}
              </NativeSelect>
            </div>
          )}
          <Button onClick={() => setEditing("new")} size="sm" variant="outline">
            <Plus aria-hidden />
            Add bank
          </Button>
        </>
      }
      description="Freistellungsauftrag: capital income that stays untaxed"
      title="Saver's allowance"
    >
      <Loaded state={taxes}>
        {(data) => (
          <div className="space-y-4">
            <TaxSummary taxes={data} />
            {data.lines.length === 0 ? (
              <Empty>No bank entered for {data.year}.</Empty>
            ) : (
              <ul className="divide-y border-t text-[13px]">
                {data.lines.map((line) => (
                  <Bank key={line.id} line={line} onEdit={setEditing} />
                ))}
              </ul>
            )}
          </div>
        )}
      </Loaded>
      {editing && shown && (
        <AllowanceDialog
          line={editing === "new" ? undefined : editing}
          onClose={() => setEditing(undefined)}
          year={shown.year}
        />
      )}
    </Panel>
  );
}

function yearsOf(taxes: TaxesView) {
  return [...new Set([taxes.year, ...taxes.years])].sort((a, b) => b - a);
}

function Bank({
  line,
  onEdit,
}: {
  line: TaxAllowanceLine;
  onEdit: (line: TaxAllowanceLine) => void;
}) {
  const { allowance } = line;
  const used = allowance.used ?? 0;
  return (
    <li className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)] gap-4 py-2">
      <span className="min-w-0">
        <LinkButton onClick={() => onEdit(line)}>
          {allowance.institution}
        </LinkButton>
        <span className="block text-muted-foreground text-xs">
          {[allowance.as_of && `as of ${date(allowance.as_of)}`, allowance.note]
            .filter(Boolean)
            .join(" · ")}
        </span>
      </span>
      {allowance.granted === undefined ? (
        <span className="text-right text-muted-foreground tabular-nums">
          {euro(used)} used, nothing granted
        </span>
      ) : (
        <span className="space-y-1 pt-1.5">
          <Meter
            label={`${allowance.institution}: used`}
            value={allowance.granted > 0 ? used / allowance.granted : 0}
          />
          <span className="flex flex-wrap justify-between gap-x-3 text-xs tabular-nums">
            <span className="text-muted-foreground">
              {euro(used)} of {euro(allowance.granted)}
            </span>
            <span className="font-medium">{euro(line.left)} left</span>
          </span>
        </span>
      )}
    </li>
  );
}

/** The tool would change what was entered for this bank already. */
async function add(allowance: Allowance) {
  const { institution, year } = allowance;
  const { lines } = await callTool("taxes", { year });
  const same = lines.find((line) =>
    sameName(line.allowance.institution, institution)
  );
  if (same) {
    throw new Error(
      `“${same.allowance.institution}” is already in the list for ${year}. Choose it there to change it.`
    );
  }
  await callTool("set_tax_allowance", allowance);
}

function AllowanceDialog({
  line,
  onClose,
  year,
}: {
  line?: TaxAllowanceLine;
  onClose: () => void;
  year: number;
}) {
  const before: Partial<Allowance> = line?.allowance ?? {
    as_of: today(),
    year,
  };
  const [draft, setDraft] = useState(before);
  const [dated, setDated] = useState(false);
  const { data: accounts } = useTool("accounts", {});
  const banks = new Set(
    accounts?.accounts.map((account) => account.institution).filter(Boolean)
  );
  const set = (change: Partial<Allowance>) =>
    setDraft((previous) => ({ ...previous, ...change }));

  const save = () => {
    const { institution, year: ofYear } = draft;
    return line
      ? callTool("set_tax_allowance", {
          ...changes(before, draft),
          // these two name the entry, the tool needs them for every change
          institution,
          year: ofYear,
        })
      : add({ ...draft, institution, year: ofYear });
  };

  return (
    <FormDialog
      extra={
        line && (
          <DeleteButton
            consequence={`Only the entry for ${year} is deleted.`}
            id={line.id}
            kind="tax_allowance"
            name={line.allowance.institution}
            onDeleted={onClose}
          />
        )
      }
      onClose={onClose}
      onSubmit={save}
      submit={line ? "Save" : "Add"}
      title={line ? `${line.allowance.institution} ${year}` : "Add a bank"}
    >
      <div className="grid gap-4 sm:grid-cols-2">
        {!line && (
          <>
            <TextField
              label="Bank or broker"
              onChange={(institution) => set({ institution })}
              required
              suggestions={[...banks]}
              value={draft.institution}
            />
            <NumberField
              label="Year"
              min={2009}
              onChange={(value) => set({ year: value })}
              required
              value={draft.year}
            />
          </>
        )}
        <AmountField
          hint="Empty: nothing granted there, e.g. a foreign broker"
          label="Granted"
          min={0}
          onChange={(granted) => set({ granted })}
          value={draft.granted}
        />
        <AmountField
          label="Used so far"
          min={0}
          onChange={(used) => set(dated ? { used } : { as_of: today(), used })}
          value={draft.used}
        />
        <DateField
          label="As of"
          onChange={(as_of) => {
            setDated(true);
            set({ as_of });
          }}
          value={draft.as_of}
        />
      </div>
      <TextField
        label="Note"
        onChange={(note) => set({ note })}
        value={draft.note}
      />
    </FormDialog>
  );
}
