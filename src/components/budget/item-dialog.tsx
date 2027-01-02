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
import Status from "@/components/shared/status";
import { changes } from "@/lib/changes";
import { date, euro } from "@/lib/format";
import {
  COST_TYPES,
  DEBITS,
  every,
  ITEM_KINDS,
  MATCHED_BY,
} from "@/lib/labels";
import { callTool } from "@/lib/tools";
import {
  type Booked,
  type BudgetItem,
  CostType,
  type Day,
  Debit,
  ItemKind,
} from "@/models/typeshare_definitions";
import ChangeFrom, { changeDays, usualChange } from "./change-from";
import EndOrDelete from "./end-or-delete";

/** What decides my share: changing it would also change past months. */
const COST_FIELDS = ["amount", "interval_months", "split_by", "paid_by"];

const INTERVALS = [1, 3, 6, 12];

interface ItemDialogProps {
  areas: string[];
  /** What the transactions say about the item. It is only shown, never stored */
  booked?: Booked;
  /** Leave out to create an item */
  id?: number;
  item: Partial<BudgetItem>;
  /** From the due date entered, or else from the transactions */
  nextDue?: Day;
  onClose: () => void;
  /** Recurring payments that belong to no item yet */
  payees: string[];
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
      shared && item.debit !== Debit.Share
        ? item.others_pay_days_after
        : undefined,
    paid_by: isIncome ? undefined : item.paid_by,
    shared_with: shared ? item.shared_with : undefined,
    split_by: isIncome ? 1 : item.split_by,
  };
}

/** A due date only has to be entered if the transactions do not show it. */
function dueHint(
  item: Partial<BudgetItem>,
  draft: Partial<BudgetItem>,
  nextDue?: Day
): string {
  if (draft.due_date) {
    return "Any known date, it repeats";
  }
  return nextDue && !item.due_date
    ? `Can stay empty: ${date(nextDue)}, from the transactions`
    : "Can stay empty if the transactions show it";
}

function debitHint(booked?: Booked): string | undefined {
  const shown = DEBITS.find(({ value }) => value === booked?.debit);
  return shown && `From the transactions: ${shown.label.toLowerCase()}`;
}

/** Not entered, the transactions can show that the full amount is debited and when the others pay. */
function isPaidBack(item: Partial<BudgetItem>, booked?: Booked): boolean {
  return isShared(item) && (item.debit ?? booked?.debit) === Debit.Full;
}

function othersPayHint(booked?: Booked): string {
  const days = booked?.others_pay_days_after;
  return days === undefined
    ? "Days after the due date, 0 = on the same day"
    : `Can stay empty: ${days} days after the due date the last time`;
}

function potHint(item: Partial<BudgetItem>, pots: string[]): string {
  if (item.pot && !pots.includes(item.pot)) {
    return "A new pot";
  }
  return item.kind === ItemKind.Income
    ? "E.g. a voucher card. Empty: on the main account"
    : "Empty: stays on the main account";
}

function foundHint(booked?: Booked): string {
  return booked
    ? `Finds ${booked.payee}, last ${date(booked.last)} with ${euro(booked.amount)}: ${MATCHED_BY[booked.matched_by]}.`
    : "Finds no transactions so far.";
}

/** What an item is recognised by is only worth something if it finds its payments. */
async function problemWith(id: number): Promise<string | undefined> {
  const { items_without_transactions } = await callTool(
    "recurring_payments",
    {}
  );
  return items_without_transactions.find((open) => open.id === id)?.problem;
}

export default function ItemDialog({
  areas,
  booked,
  id,
  item,
  nextDue,
  onClose,
  payees,
  pots,
}: ItemDialogProps) {
  const [problem, setProblem] = useState<string>();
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
  const paidBack = isPaidBack(draft, booked);
  const intervals = [...new Set([...INTERVALS, item.interval_months])].sort(
    (a, b) => a - b
  );

  const save = async () => {
    const saved = await callTool("set_budget_item", {
      ...(isNew ? tidy(draft) : changed),
      // from its first day on it is the same version with another amount
      change_from: asksWhen && from !== item.valid_from ? from : undefined,
      id,
    });
    const isAsked = draft.payee && (isNew || Object.hasOwn(changed, "payee"));
    const found = isAsked && (await problemWith(saved.id));
    if (found) {
      setProblem(found);
      return false;
    }
  };

  if (problem) {
    return (
      <FormDialog
        cancel={false}
        className="sm:max-w-md"
        onClose={onClose}
        onSubmit={() => Promise.resolve()}
        submit="Close"
        title={`${draft.name} is saved`}
      >
        <Status className="text-sm" state="warning">
          But its payments are not found by “{draft.payee}”: {problem}. All
          words have to occur in the payee or the text of a transaction. Look it
          up under Transactions and change it here.
        </Status>
      </FormDialog>
    );
  }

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
          options={intervals.map((value) => ({ label: every(value), value }))}
          value={draft.interval_months}
        />
        <DateField
          className="sm:col-span-2"
          hint={dueHint(item, draft, nextDue)}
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
          className="sm:col-span-6"
          hint={
            <>
              Payee, IBAN or words from the text of the transactions, if the
              name is not enough. A semicolon separates alternatives.{" "}
              {!isNew && foundHint(booked)}
            </>
          }
          label="Recognise by"
          onChange={(payee) => set({ payee })}
          suggestions={payees}
          value={draft.payee}
        />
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
        <TextField
          className={isExpense ? "sm:col-span-2" : "sm:col-span-3"}
          hint={potHint(draft, pots)}
          label={draft.kind === ItemKind.Income ? "Arrives in the pot" : "Pot"}
          onChange={(pot) => set({ pot })}
          suggestions={pots}
          value={draft.pot}
        />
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
                hint={debitHint(booked)}
                label="What leaves my account"
                none="Not known"
                onChange={(debit) => set({ debit })}
                options={DEBITS}
                value={draft.debit}
              />
            </>
          )}
          {paidBack && (
            <NumberField
              className="sm:col-span-3"
              hint={othersPayHint(booked)}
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
            className={paidBack ? "sm:col-span-3" : "sm:col-span-4"}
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
