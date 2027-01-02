"use client";

import { useState } from "react";
import Amount from "@/components/shared/amount";
import { Button } from "@/components/ui/button";
import { date, plain } from "@/lib/format";
import { cn } from "@/lib/utils";
import type {
  TransactionEntry,
  TransactionsView,
} from "@/models/typeshare_definitions";

/** The most the tool lists at once */
export const MOST = 1000;

/** Gives way first when the table gets narrow. */
const WIDE = "hidden @2xl:table-cell";

interface TransactionTableProps {
  onMore: () => void;
  view: TransactionsView;
}

export default function TransactionTable({
  onMore,
  view,
}: TransactionTableProps) {
  const { total, transactions } = view;
  const head =
    "sticky top-14 z-10 border-b bg-card px-2 py-2 font-medium text-muted-foreground text-xs";
  const more = total.count - transactions.length;
  return (
    <div className="@container">
      <table className="w-full table-fixed border-separate border-spacing-0 text-[13px]">
        <thead>
          <tr>
            <th
              className={cn(head, "w-28 rounded-tl-lg pl-4 text-left")}
              scope="col"
            >
              Date
            </th>
            <th className={cn(head, "text-left")} scope="col">
              From or to
            </th>
            <th className={cn(head, WIDE, "w-[17%] text-left")} scope="col">
              Account
            </th>
            <th className={cn(head, "w-[21%] text-left")} scope="col">
              Budget item
            </th>
            <th
              className={cn(head, "w-32 rounded-tr-lg pr-4 text-right")}
              scope="col"
            >
              Amount
            </th>
          </tr>
        </thead>
        <tbody>
          {transactions.map((transaction) => (
            <Row key={transaction.id} transaction={transaction} />
          ))}
        </tbody>
      </table>
      {more > 0 && (
        <div className="flex min-h-12 items-center justify-between gap-4 border-t px-4 py-2 text-[13px]">
          <span className="text-muted-foreground">
            The newest {plain(transactions.length)} of {plain(total.count)} are
            shown
            {transactions.length >= MOST &&
              ". Choose a period or search for something to see older ones"}
          </span>
          {transactions.length < MOST && (
            <Button onClick={onMore} size="sm" variant="outline">
              Show more
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

/** The text of the bank can be long, so it only shows its beginning until the row is opened. */
function Row({ transaction }: { transaction: TransactionEntry }) {
  const [open, setOpen] = useState(false);
  const cell = "border-b border-border/60 px-2 py-1.5 align-top";
  const { account, amount, counterparty, currency, text } = transaction;
  return (
    // the name is the button, the row only makes it larger
    <tr
      className={cn(
        "cursor-pointer hover:bg-accent/70",
        open && "bg-accent/70"
      )}
      onClick={() => setOpen(!open)}
    >
      <td
        className={cn(
          cell,
          "whitespace-nowrap pl-4 text-muted-foreground tabular-nums"
        )}
      >
        {date(transaction.date)}
      </td>
      <td className={cell}>
        <button
          aria-expanded={open}
          className={cn(
            "block max-w-full rounded-sm text-left outline-none focus-visible:ring-2 focus-visible:ring-ring",
            open ? "break-words" : "truncate"
          )}
          title={open ? undefined : counterparty || text}
          type="button"
        >
          {counterparty || text}
        </button>
        {counterparty && (
          <span
            className={cn(
              "block text-muted-foreground text-xs",
              open ? "break-words" : "truncate"
            )}
            title={open ? undefined : text}
          >
            {text}
          </span>
        )}
        {/* a narrow table has no column for it */}
        <span className="block @2xl:hidden text-muted-foreground text-xs">
          {account}
        </span>
      </td>
      <td className={cn(cell, WIDE, "break-words text-muted-foreground")}>
        {account}
      </td>
      <td className={cn(cell, "break-words")}>
        {transaction.budget_item}
        {transaction.own_transfer && (
          <span className="block text-muted-foreground">
            {transfer(transaction)}
          </span>
        )}
      </td>
      <td className={cn(cell, "pr-4 text-right font-semibold")}>
        <Amount currency={currency} plus value={amount} />
      </td>
    </tr>
  );
}

function transfer({ amount, other_account }: TransactionEntry): string {
  if (!other_account) {
    return "Own transfer";
  }
  return amount < 0 ? `To ${other_account}` : `From ${other_account}`;
}
