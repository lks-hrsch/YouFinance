"use client";

import { useState } from "react";
import Amount from "@/components/shared/amount";
import DeleteButton from "@/components/shared/delete-button";
import LinkButton from "@/components/shared/link-button";
import { ErrorNote } from "@/components/shared/states";
import { date } from "@/lib/format";
import { useTool } from "@/lib/tools";
import type { AccountView } from "@/models/typeshare_definitions";

const SHORT = 3;

/** The balances somebody typed in, newest first. Those that come from bookings or positions cannot be deleted. */
export default function EnteredBalances({ account }: { account: AccountView }) {
  // only the exported plan has all balances, and only the entered ones
  const plan = useTool("export_plan", {});
  const [all, setAll] = useState(false);
  if (plan.error) {
    return <ErrorNote message={plan.error} onRetry={plan.reload} />;
  }
  const balances =
    plan.data?.accounts
      .find(({ name }) => name === account.name)
      ?.balances.toReversed() ?? [];
  if (balances.length === 0) {
    return null;
  }
  return (
    <section className="border-t pt-4 text-[13px]">
      <h3 className="mb-1 font-medium">Balances entered by hand</h3>
      <ul className="divide-y">
        {balances.slice(0, all ? undefined : SHORT).map((balance) => (
          <li
            className="flex items-center justify-between gap-4 py-0.5"
            key={balance.date}
          >
            <span className="tabular-nums">{date(balance.date)}</span>
            <span className="flex items-center gap-1">
              <Amount className="font-medium" value={balance.amount} />
              <DeleteButton
                compact
                consequence="Until you enter a new one, the balance before it counts."
                date={balance.date}
                id={account.id}
                kind="balance"
                name={`the balance of ${date(balance.date)}`}
              />
            </span>
          </li>
        ))}
      </ul>
      {balances.length > SHORT && (
        <LinkButton
          className="mt-1 text-muted-foreground text-xs underline"
          onClick={() => setAll(!all)}
        >
          {all ? "Show fewer" : `Show all ${balances.length}`}
        </LinkButton>
      )}
    </section>
  );
}
