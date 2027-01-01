"use client";

import { useState } from "react";
import {
  AmountField,
  CheckField,
  ChoiceField,
  DateField,
  NumberField,
  TextField,
} from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import { changes } from "@/lib/changes";
import { euro } from "@/lib/format";
import { COST_TYPES, DEBITS, ITEM_KINDS } from "@/lib/labels";
import { callTool } from "@/lib/tools";
import {
  type BudgetItem,
  CostType,
  Debit,
  ItemKind,
} from "@/models/typeshare_definitions";
import ChangeFrom, { changeDays, usualChange } from "./change-from";
import EndOrDelete from "./end-or-delete";

/** What decides my share: changing it would also change past months. */
const COST_FIELDS = ["amount", "interval_months", "split_by", "paid_by"];

const INTERVALS = [
  { label: "every month", value: 1 },
  { label: "every 3 months", value: 3 },
  { label: "every 6 months", value: 6 },
  { label: "every year", value: 12 },
];

interface ItemDialogProps {
  areas: string[];
  /** Leave out to create an item */
  id?: number;
  item: Partial<BudgetItem>;
  onClose: () => void;
  pots: string[];
}

function isShared(item: Partial<BudgetItem>): boolean {
  return item.kind !== ItemKind.Income && item.split_by > 1 && !item.paid_by;
}

/** Clears what the form does not show for such an item, it would count without being seen. */
function tidy(item: Partial<BudgetItem>): Partial<BudgetItem> {
  const isExpense = item.kind === ItemKind.Expense;
  const isIncome = item.kind === ItemKind.Income;
  const shared = isShared(item);
  return {
    ...item,
    cost_type: isExpense ? item.cost_type : undefined,
    covered_by_emergency_fund: isExpense && item.covered_by_emergency_fund,
    debit: shared ? item.debit : undefined,
    essential: isExpense ? item.essential : true,
    others_pay_days_after:
      shared && item.debit === Debit.Full
        ? item.others_pay_days_after
        : undefined,
    paid_by: isIncome ? undefined : item.paid_by,
    pot: isIncome ? undefined : item.pot,
    shared_with: shared ? item.shared_with : undefined,
    split_by: isIncome ? 1 : item.split_by,
  };
}

export default function ItemDialog({
  areas,
  id,
  item,
  onClose,
  pots,
}: ItemDialogProps) {
  const [draft, setDraft] = useState(item);
  const [days] = useState(() => changeDays(item));
  const [from, setFrom] = useState(() => usualChange(days));
  const isNew = id === undefined;
  const set = (change: Partial<BudgetItem>) =>
    setDraft((previous) => ({ ...previous, ...change }));

  const changed = changes(tidy(item), tidy(draft));
  const asksWhen =
    !isNew && COST_FIELDS.some((field) => Object.hasOwn(changed, field));
  const isExpense = draft.kind === ItemKind.Expense;
  const shared = isShared(draft);
  const intervals = INTERVALS.some(
    ({ value }) => value === item.interval_months
  )
    ? INTERVALS
    : [
        ...INTERVALS,
        {
          label: `every ${item.interval_months} months`,
          value: item.interval_months,
        },
      ];

  const save = () =>
    callTool("set_budget_item", {
      ...(isNew ? tidy(draft) : changed),
      // from its first day on it is the same version with another amount
      change_from: asksWhen && from !== item.valid_from ? from : undefined,
      id,
    });

  return (
    <FormDialog
      className="sm:max-w-2xl"
      extra={
        !isNew && (
          <EndOrDelete
            id={id}
            name={item.name}
            onDone={onClose}
            validFrom={item.valid_from}
            validTo={item.valid_to}
          />
        )
      }
      onClose={onClose}
      onSubmit={save}
      submit={isNew ? "Add" : "Save"}
      title={isNew ? "Add to the budget" : item.name}
    >
      <div className="grid gap-4 sm:grid-cols-6">
        <TextField
          className="sm:col-span-4"
          label="Name"
          onChange={(name) => set({ name })}
          required
          value={draft.name}
        />
        <ChoiceField
          className="sm:col-span-2"
          label="Kind"
          onChange={(kind) => set({ kind })}
          options={ITEM_KINDS}
          value={draft.kind}
        />
        <AmountField
          className="sm:col-span-2"
          hint="The whole bill, before sharing"
          label="Amount"
          min={0}
          onChange={(amount) => set({ amount })}
          required
          value={draft.amount}
        />
        <ChoiceField
          className="sm:col-span-2"
          label="How often"
          onChange={(interval_months) => set({ interval_months })}
          options={intervals}
          value={draft.interval_months}
        />
        <DateField
          className="sm:col-span-2"
          hint="Any known date, it repeats"
          label="Due on"
          onChange={(due_date) => set({ due_date })}
          value={draft.due_date}
        />
        {asksWhen && (
          <ChangeFrom
            before={euro(item.amount)}
            className="sm:col-span-6"
            days={days}
            onChange={setFrom}
            start={item.valid_from}
            value={from}
          />
        )}
        <TextField
          className={isExpense ? "sm:col-span-2" : "sm:col-span-3"}
          hint="e.g. housing, mobility, pets"
          label="Area of life"
          onChange={(area) => set({ area })}
          required
          suggestions={areas}
          value={draft.area}
        />
        {isExpense && (
          <ChoiceField
            className="sm:col-span-2"
            hint={
              draft.cost_type === CostType.Security
                ? "Insurance, pension"
                : undefined
            }
            label="Type of cost"
            none="Choose …"
            onChange={(cost_type) => set({ cost_type })}
            options={COST_TYPES}
            required
            value={draft.cost_type}
          />
        )}
        {draft.kind !== ItemKind.Income && (
          <TextField
            className={isExpense ? "sm:col-span-2" : "sm:col-span-3"}
            hint={
              draft.pot && !pots.includes(draft.pot)
                ? "A new pot"
                : "Empty: stays on the main account"
            }
            label="Pot"
            onChange={(pot) => set({ pot })}
            suggestions={pots}
            value={draft.pot}
          />
        )}
      </div>

      {isExpense && (
        <div className="grid gap-4 sm:grid-cols-2">
          <CheckField
            hint="Cannot be cut without changing the basics of life"
            label="Essential"
            onChange={(essential) => set({ essential })}
            value={draft.essential}
          />
          <CheckField
            hint="Goes on without income"
            label="The emergency fund has to cover it"
            onChange={(covered_by_emergency_fund) =>
              set({ covered_by_emergency_fund })
            }
            value={draft.covered_by_emergency_fund}
          />
        </div>
      )}

      {draft.kind !== ItemKind.Income && (
        <fieldset className="grid gap-4 border-t pt-4 sm:grid-cols-6">
          <legend className="sr-only">Who pays</legend>
          <NumberField
            className="sm:col-span-2"
            hint="1 = only me"
            label="People sharing the cost"
            min={1}
            onChange={(split_by) => set({ split_by })}
            required
            value={draft.split_by}
          />
          {shared && (
            <>
              <TextField
                className="sm:col-span-2"
                label="Shared with"
                onChange={(shared_with) => set({ shared_with })}
                value={draft.shared_with}
              />
              <ChoiceField
                className="sm:col-span-2"
                label="What leaves my account"
                none="Not known"
                onChange={(debit) => set({ debit })}
                options={DEBITS}
                value={draft.debit}
              />
            </>
          )}
          {shared && draft.debit === Debit.Full && (
            <NumberField
              className="sm:col-span-3"
              hint="Days after the due date, 0 = on the same day"
              label="The others pay me back after"
              min={0}
              onChange={(others_pay_days_after) =>
                set({ others_pay_days_after })
              }
              unit="d"
              value={draft.others_pay_days_after}
            />
          )}
          <TextField
            className={
              shared && draft.debit === Debit.Full
                ? "sm:col-span-3"
                : "sm:col-span-4"
            }
            hint="Listed, but not part of my budget"
            label="Somebody else pays all of it"
            onChange={(paid_by) => set({ paid_by })}
            placeholder="e.g. employer"
            value={draft.paid_by}
          />
        </fieldset>
      )}

      <div className="grid gap-4 border-t pt-4 sm:grid-cols-6">
        <DateField
          className="sm:col-span-2"
          label="First day"
          onChange={(valid_from) => set({ valid_from })}
          value={draft.valid_from}
        />
        <DateField
          className="sm:col-span-2"
          hint="Set it when the contract ends"
          label="Last day"
          onChange={(valid_to) => set({ valid_to })}
          value={draft.valid_to}
        />
        <NumberField
          className="sm:col-span-2"
          hint="Smaller numbers come first"
          label="Place in the list"
          onChange={(sort_order) => set({ sort_order })}
          value={draft.sort_order}
        />
        <TextField
          className="sm:col-span-6"
          label="Note"
          multiline
          onChange={(note) => set({ note })}
          value={draft.note}
        />
      </div>
    </FormDialog>
  );
}
