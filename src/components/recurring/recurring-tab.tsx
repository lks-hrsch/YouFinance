"use client";

import type { Editing } from "@/components/budget/item-editor";
import Amount from "@/components/shared/amount";
import Panel from "@/components/shared/panel";
import { Empty, Loaded } from "@/components/shared/states";
import Tile, { Tiles } from "@/components/shared/tile";
import { budgetLines } from "@/lib/budget";
import { date } from "@/lib/format";
import { useTool } from "@/lib/tools";
import {
  type AccountBookings,
  Direction,
  ItemKind,
  type RecurringPayment,
  StreamStatus,
} from "@/models/typeshare_definitions";
import OpenQuestions from "./open-questions";
import { useRecognise } from "./recognise";
import RecurringTable from "./recurring-table";

interface RecurringTabProps {
  onEdit: (editing: Editing) => void;
  /** All transactions of an item of the budget */
  onShowItem: (name: string) => void;
}

/** What a payment already answers about a new item. When it is due is not entered: the transactions say it. */
function itemFor(payment: RecurringPayment): Editing {
  return {
    nextDue: payment.next_expected,
    start: {
      // the budget is in euros
      amount: payment.currency === "EUR" ? payment.usual_amount : undefined,
      interval_months: payment.interval_months,
      kind:
        payment.direction === Direction.In ? ItemKind.Income : ItemKind.Expense,
      name: payment.payee,
      // a semicolon would separate alternatives
      payee: payment.payee.replaceAll(";", " "),
    },
  };
}

/** What comes back, which item of the budget it is, and the few things only the user can answer. */
export default function RecurringTab({
  onEdit,
  onShowItem,
}: RecurringTabProps) {
  const recurring = useTool("recurring_payments", { include_ended: true });
  const notPlanned = useTool("recurring_payments", { not_in_plan: true });
  const budget = useTool("budget", {});
  const recognise = useRecognise();

  const withDueDate = new Set(
    budget.data &&
      budgetLines(budget.data)
        .filter((line) => line.item.due_date)
        .map((line) => line.id)
  );
  // an item that has ended is only in the months before
  const edit = ({ budget_item, last, status }: RecurringPayment) =>
    onEdit({
      id: budget_item.id,
      month: status === StreamStatus.Ended ? last.slice(0, 7) : undefined,
    });

  return (
    <div className="grid gap-4">
      {recognise.note}
      <Loaded className="grid gap-4" state={recurring}>
        {(data) => (
          <>
            {budget.data && (
              <OpenQuestions
                items={data.items_without_transactions.filter(
                  (item) => !withDueDate.has(item.id)
                )}
                onEditItem={(id) => onEdit({ id })}
                recognise={recognise}
              />
            )}
            <Tiles className="grid-cols-3">
              <Tile
                label="Goes out per month"
                value={<Amount value={data.out_per_month} />}
              >
                Without transfers between your own accounts
              </Tile>
              <Tile
                label="Not in your plan"
                value={<Amount value={notPlanned.data?.out_per_month} />}
              >
                Part of what goes out per month
              </Tile>
              <Tile
                label="Comes in per month"
                value={<Amount value={data.in_per_month} />}
              >
                Salary and everything else that comes back
              </Tile>
            </Tiles>
            <OtherCurrencies payments={data.payments} />
            <Panel flush>
              {data.payments.length === 0 ? (
                <div className="px-4 py-3">
                  <Empty>
                    Nothing comes back yet. A monthly payment is recognised once
                    it was booked three times.
                  </Empty>
                </div>
              ) : (
                <RecurringTable
                  onAdd={(payment) => onEdit(itemFor(payment))}
                  onEditItem={edit}
                  onShowItem={onShowItem}
                  payments={data.payments}
                  recognise={recognise}
                />
              )}
            </Panel>
            <KnownDays accounts={data.known_days} />
          </>
        )}
      </Loaded>
    </div>
  );
}

/** The sums are in euros, there is no rate to convert with. */
function OtherCurrencies({ payments }: { payments: RecurringPayment[] }) {
  const payees = payments
    .filter(
      ({ currency, own_transfer, status }) =>
        currency !== "EUR" && !own_transfer && status !== StreamStatus.Ended
    )
    .map(({ payee }) => payee);
  return (
    payees.length > 0 && (
      <p className="-mt-2.5 px-1 text-muted-foreground text-xs">
        Not in these sums, because it is not in euros: {payees.join(", ")}
      </p>
    )
  );
}

/** Nothing can be recognised in days that were never imported. */
function KnownDays({ accounts }: { accounts: AccountBookings[] }) {
  return (
    <Panel
      description="A rhythm shows after three payments, for yearly bills after two. Something missing? Import older statements."
      title="Worked out from these transactions"
    >
      <ul className="grid gap-x-8 gap-y-1 text-[13px] sm:grid-cols-2 lg:grid-cols-3">
        {accounts.map(({ account, first, last }) => (
          <li className="flex justify-between gap-3" key={account}>
            <span>{account}</span>
            <span className="text-right text-muted-foreground tabular-nums">
              {date(first)} – {date(last)}
            </span>
          </li>
        ))}
      </ul>
    </Panel>
  );
}
