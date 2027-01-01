"use client";

import { ConfirmButton } from "@/components/recurring/open-questions";
import { useRecognise } from "@/components/recurring/recognise";
import Amount from "@/components/shared/amount";
import DueDate from "@/components/shared/due-date";
import LinkButton from "@/components/shared/link-button";
import Panel from "@/components/shared/panel";
import { Empty } from "@/components/shared/states";
import Status from "@/components/shared/status";
import { date, euro, plain, sentence } from "@/lib/format";
import { every } from "@/lib/labels";
import { cn } from "@/lib/utils";
import type {
  Candidate,
  OpenItem,
  ReserveGap,
  ReserveView,
} from "@/models/typeshare_definitions";

/** Target and balance of the bills account in one sentence each. Also used on the overview. */
export function ReserveSummary({ reserve }: { reserve: ReserveView }) {
  const known = reserve.target !== undefined;
  return (
    <div className="grid gap-2">
      <dl className="grid grid-cols-2 gap-x-6">
        <div>
          <dt className="text-muted-foreground text-xs">
            {known ? "Must be on it today" : "Must be on it today, at least"}
          </dt>
          <dd className="font-semibold text-2xl">
            {euro(reserve.target ?? reserve.at_least)}
          </dd>
        </div>
        <div>
          <dt className="text-muted-foreground text-xs">
            Is on it
            {reserve.balance_date && ` (${date(reserve.balance_date)})`}
          </dt>
          <dd className="font-semibold text-2xl">{euro(reserve.balance)}</dd>
        </div>
      </dl>
      {reserve.difference !== undefined && (
        <Status
          className="text-sm"
          state={reserve.difference < 0 ? "bad" : "good"}
        >
          {reserve.difference < 0 ? (
            <>{euro(-reserve.difference)} too little</>
          ) : (
            <>
              {known ? "Enough" : "Enough for what is known"},{" "}
              {euro(reserve.difference)} more than needed
            </>
          )}
        </Status>
      )}
      {reserve.missing.length > 0 && (
        <Status className="text-sm" state="info">
          {known ? "Incomplete" : "No exact target yet"}:{" "}
          {reserve.missing.length === 1
            ? "one detail is missing"
            : `${reserve.missing.length} details are missing`}
        </Status>
      )}
    </div>
  );
}

/** A payment the missing date could come from, said in words. */
function suggestion({
  account,
  amount,
  interval_months,
  last,
  payee,
  reason,
}: Candidate): string {
  const often = interval_months ? ` ${every(interval_months)}, last` : " on";
  return `Is it ${payee}, ${euro(amount)}${often} ${date(last)}, ${account}? (${reason})`;
}

interface BillsAccountProps {
  onEditItem: (id: number) => void;
  /** Items whose payments are not known for certain */
  open?: OpenItem[];
  reserve: ReserveView;
}

export default function BillsAccount({
  onEditItem,
  open = [],
  reserve,
}: BillsAccountProps) {
  const recognise = useRecognise();
  /** With the first thing that is missing for an item */
  const candidateFor = (gap: ReserveGap) =>
    reserve.missing.find((other) => other.id === gap.id) === gap
      ? open.find((item) => item.id === gap.id)?.candidates[0]
      : undefined;
  const head = "px-2 py-2 font-medium text-muted-foreground text-xs";
  const cell = "border-t px-2 py-1.5";
  const othersPay = reserve.items.some((item) => item.paid_by_others_before);
  return (
    <Panel
      description={
        <>
          {reserve.pots.length > 0
            ? `Pays the bills of: ${reserve.pots.join(", ")}`
            : "No account and pots chosen yet, see Settings"}
          {reserve.next_refill && `. Next refill ${date(reserve.next_refill)}`}
        </>
      }
      flush
      title={reserve.account ?? "Bills account"}
    >
      <div className="space-y-3 px-4 pb-4">
        <ReserveSummary reserve={reserve} />
        {recognise.note}
      </div>
      {reserve.missing.length > 0 && (
        <div className="border-t px-4 py-3 text-[13px]">
          <h3 className="mb-1 font-semibold">Missing</h3>
          <ul className="space-y-1">
            {reserve.missing.map((gap) => {
              const candidate = candidateFor(gap);
              return (
                <li key={`${gap.name}: ${gap.problem}`}>
                  {gap.id === undefined ? (
                    <span className="font-medium">{gap.name}</span>
                  ) : (
                    <LinkButton
                      className="font-medium underline"
                      onClick={() => onEditItem(gap.id)}
                    >
                      {gap.name}
                    </LinkButton>
                  )}
                  : {sentence(gap.problem)}
                  {candidate && (
                    <span className="mt-1 mb-2 flex flex-wrap items-center justify-between gap-x-3 gap-y-1 rounded-md bg-muted/60 px-2 py-1.5">
                      <span className="min-w-0 flex-1 basis-64">
                        {suggestion(candidate)}
                      </span>
                      <ConfirmButton
                        candidate={candidate}
                        item={{ id: gap.id, name: gap.name }}
                        recognise={recognise}
                      />
                    </span>
                  )}
                </li>
              );
            })}
          </ul>
        </div>
      )}
      {reserve.items.length === 0 ? (
        <div className="px-4 pb-3">
          <Empty>No bills are paid from this account yet.</Empty>
        </div>
      ) : (
        <div className="overflow-x-auto border-t">
          <table className="w-full text-[13px]">
            <thead>
              <tr>
                <th className={cn(head, "pl-4 text-left")} scope="col">
                  Bill
                </th>
                <th
                  className={cn(head, "text-right")}
                  scope="col"
                  title="Everything this bill takes from the account up to that day"
                >
                  Leaves the account
                </th>
                <th
                  className={cn(head, "text-right")}
                  scope="col"
                  title="The day that needs the most money. Mostly the next bill, but a later one after a price rise."
                >
                  Due
                </th>
                <th
                  className={cn(head, "text-right")}
                  scope="col"
                  title="Monthly transfers that still arrive before the bill is due"
                >
                  Refills before
                </th>
                {othersPay && (
                  <th className={cn(head, "text-right")} scope="col">
                    Others pay before
                  </th>
                )}
                <th className={cn(head, "pr-4 text-right")} scope="col">
                  Needed today
                </th>
              </tr>
            </thead>
            <tbody>
              {reserve.items.map((item) => (
                <tr key={item.id}>
                  <td className={cn(cell, "pl-4")}>
                    <LinkButton onClick={() => onEditItem(item.id)}>
                      {item.name}
                    </LinkButton>
                  </td>
                  <td className={cn(cell, "text-right")}>
                    <Amount value={item.outflow} />
                  </td>
                  <td
                    className={cn(
                      cell,
                      "whitespace-nowrap text-right tabular-nums"
                    )}
                  >
                    <DueDate
                      day={item.due}
                      fromTransactions={item.due_from_transactions}
                    />
                  </td>
                  <td className={cn(cell, "whitespace-nowrap text-right")}>
                    <span className="text-muted-foreground tabular-nums">
                      {plain(item.refills_before_due)} ×{" "}
                      {euro(item.monthly_share)}
                    </span>
                  </td>
                  {othersPay && (
                    <td
                      className={cn(cell, "text-right text-muted-foreground")}
                    >
                      <Amount value={item.paid_by_others_before} />
                    </td>
                  )}
                  <td className={cn(cell, "pr-4 text-right font-semibold")}>
                    <Amount value={item.target} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Panel>
  );
}
