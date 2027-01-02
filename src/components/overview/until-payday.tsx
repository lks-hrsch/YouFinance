"use client";

import { useState } from "react";
import Amount from "@/components/shared/amount";
import { Empty } from "@/components/shared/states";
import Status from "@/components/shared/status";
import { Button } from "@/components/ui/button";
import { date, euro, NOTHING, sentence } from "@/lib/format";
import type {
  ExpectedPayment,
  UntilPaydayView,
} from "@/models/typeshare_definitions";

/** Payments shown before asking for more; they stand in two columns */
const SHOWN = 10;

/** How much can still be spent before the next salary, and what was set aside for it. */
export default function UntilPayday({ view }: { view: UntilPaydayView }) {
  const { available, balance, days, expected, missing, payday, per_day } = view;
  const tooLittle = available < 0;
  return (
    <div className="grid gap-x-10 gap-y-4 lg:grid-cols-[21rem_minmax(0,1fr)]">
      <div className="space-y-3">
        <dl className="grid grid-cols-2 gap-x-6">
          <div>
            <dt className="text-muted-foreground text-xs">
              {payday ? `Left until ${date(payday)}` : "Left"}
            </dt>
            <dd className="font-semibold text-2xl">{euro(available)}</dd>
          </div>
          {!tooLittle && (
            <div>
              <dt className="text-muted-foreground text-xs">
                Per day{days && `, for ${days} ${days === 1 ? "day" : "days"}`}
              </dt>
              <dd className="font-semibold text-2xl">{euro(per_day)}</dd>
            </div>
          )}
        </dl>
        {tooLittle && (
          <Status className="text-sm" state="bad">
            {euro(-available)} too little for what is still expected
          </Status>
        )}
        <dl className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-1 text-[13px]">
          <dt>
            {view.account ?? "Balance"}
            {view.balance_date && (
              <span className="text-muted-foreground">
                {" "}
                on {date(view.balance_date)}
              </span>
            )}
          </dt>
          <dd className="text-right">
            <Amount value={balance} />
          </dd>
          <dt>Still comes in</dt>
          <dd className="text-right">
            <Amount plus value={view.still_in} />
          </dd>
          <dt>Still goes out</dt>
          <dd className="text-right">
            <Amount value={-view.still_out} />
          </dd>
        </dl>
        <p className="text-muted-foreground text-xs">
          Nothing is set aside for food and other spending that does not come
          back regularly.
        </p>
      </div>
      <div className="min-w-0 space-y-3">
        {missing.length > 0 && (
          <ul className="space-y-1 text-[13px]">
            {missing.map((problem) => (
              <li key={problem}>
                <Status state="warning">{sentence(problem)}</Status>
              </li>
            ))}
          </ul>
        )}
        {payday && <Expected payments={expected} />}
      </div>
    </div>
  );
}

function Expected({ payments }: { payments: ExpectedPayment[] }) {
  const [all, setAll] = useState(false);
  if (payments.length === 0) {
    return <Empty>Nothing else is expected before.</Empty>;
  }
  const shown = all ? payments : payments.slice(0, SHOWN);
  return (
    <>
      <ul className="gap-x-10 text-[13px] md:columns-2">
        {shown.map((payment) => (
          <li
            className="grid break-inside-avoid grid-cols-[3.25rem_minmax(0,1fr)_auto] gap-2 pb-1"
            key={`${payment.date} ${payment.payee} ${payment.other_account} ${payment.amount}`}
          >
            <span className="text-muted-foreground tabular-nums">
              {date(payment.date, Number(payment.date.slice(0, 4)))}
            </span>
            <span className="min-w-0">
              <span className="block truncate" title={payment.payee}>
                {nameOf(payment)}
              </span>
              {payment.late && (
                <Status className="text-xs" state="warning">
                  late, not booked yet
                </Status>
              )}
            </span>
            <span className="text-right">
              {payment.varies && (
                <span className="text-muted-foreground">about </span>
              )}
              <Amount className="font-medium" plus value={payment.amount} />
            </span>
          </li>
        ))}
      </ul>
      {payments.length > shown.length && (
        <Button
          className="-ml-2 text-muted-foreground"
          onClick={() => setAll(true)}
          size="xs"
          variant="ghost"
        >
          Show {payments.length - shown.length} more until{" "}
          {date(payments.at(-1).date)}
        </Button>
      )}
    </>
  );
}

function nameOf({
  amount,
  budget_item,
  other_account,
  payee,
}: ExpectedPayment): string {
  if (budget_item) {
    return budget_item;
  }
  if (other_account) {
    return amount < 0 ? `To ${other_account}` : `From ${other_account}`;
  }
  return payee || NOTHING;
}
