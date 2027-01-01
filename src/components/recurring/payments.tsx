"use client";

import { useState } from "react";
import Amount from "@/components/shared/amount";
import { ErrorNote } from "@/components/shared/states";
import { Button } from "@/components/ui/button";
import { date } from "@/lib/format";
import { callTool, useOnce } from "@/lib/tools";
import type {
  Day,
  Direction,
  TransactionEntry,
} from "@/models/typeshare_definitions";

interface PaymentsProps {
  account: string;
  direction?: Direction;
  /** Ids of the transactions */
  ids: number[];
  /** Day of the newest one */
  last: Day;
}

/** Newest payments shown before asking for more */
const SHOWN = 5;
/** The most the tool lists at once */
const LIMIT = 1000;
const MAX_CALLS = 6;

/** The tool does not find transactions by their id, so go back through the account until all are there. */
async function find({ account, direction, ids, last }: PaymentsProps) {
  const wanted = new Set(ids);
  const found: TransactionEntry[] = [];
  let to = last;
  for (let call = 0; call < MAX_CALLS && wanted.size > 0; call++) {
    const { transactions } = await callTool("transactions", {
      account,
      direction,
      include_transfers: true,
      limit: LIMIT,
      to,
    });
    for (const transaction of transactions) {
      if (wanted.delete(transaction.id)) {
        found.push(transaction);
      }
    }
    if (transactions.length < LIMIT) {
      break;
    }
    to = transactions.at(-1).date;
  }
  return found;
}

/** The transactions behind a payment: what the bank wrote, so that everybody can check it. */
export default function Payments(props: PaymentsProps) {
  const { data, error } = useOnce(() => find(props));
  const [all, setAll] = useState(false);
  if (error) {
    return <ErrorNote message={error} />;
  }
  if (!data) {
    return (
      <p className="text-muted-foreground" role="status">
        Loading …
      </p>
    );
  }
  const shown = all ? data : data.slice(0, SHOWN);
  return (
    <>
      <ul className="space-y-1">
        {shown.map((payment) => (
          <li
            className="grid grid-cols-[5.5rem_minmax(0,1fr)_auto] gap-3"
            key={payment.id}
          >
            <span className="text-muted-foreground tabular-nums">
              {date(payment.date)}
            </span>
            <span className="min-w-0 break-words">
              {payment.counterparty}
              <span className="text-muted-foreground">
                {payment.counterparty && " · "}
                {payment.text}
              </span>
            </span>
            <Amount
              className="text-right font-medium"
              currency={payment.currency}
              plus
              value={payment.amount}
            />
          </li>
        ))}
      </ul>
      {data.length > shown.length && (
        <Button
          className="mt-1 -ml-2 text-muted-foreground"
          onClick={() => setAll(true)}
          size="xs"
          variant="ghost"
        >
          Show {data.length - shown.length} more
        </Button>
      )}
    </>
  );
}
