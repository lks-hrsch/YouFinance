"use client";

import { ArrowRight, ChevronRight, Plus } from "lucide-react";
import { type MouseEvent, type ReactNode, useState } from "react";
import Amount from "@/components/shared/amount";
import LinkButton from "@/components/shared/link-button";
import Status from "@/components/shared/status";
import { Button } from "@/components/ui/button";
import { date, money, NOTHING } from "@/lib/format";
import { MATCHED_BY, rhythm } from "@/lib/labels";
import { cn } from "@/lib/utils";
import {
  Direction,
  MatchedBy,
  type RecurringPayment,
  StreamStatus,
} from "@/models/typeshare_definitions";
import Payments from "./payments";
import type { Recognise } from "./recognise";

export interface RecurringActions {
  onAdd: (payment: RecurringPayment) => void;
  onEditItem: (payment: RecurringPayment) => void;
  /** All transactions of an item, in the list */
  onShowItem: (name: string) => void;
  recognise: Recognise;
}

interface RecurringTableProps extends RecurringActions {
  payments: RecurringPayment[];
}

/** Gives way first when the table gets narrow. */
const WIDE = "hidden @3xl:table-cell";

const isEnded = (payment: RecurringPayment) =>
  payment.status === StreamStatus.Ended;
const isPlanned = (payment: RecurringPayment) =>
  payment.budget_item !== undefined;

/** What comes next is on top; what is overdue comes first of all. */
function byNext(a: RecurringPayment, b: RecurringPayment): number {
  const next = (payment: RecurringPayment) =>
    payment.missing_since ?? payment.next_expected ?? payment.last;
  return next(a).localeCompare(next(b));
}

/** A transfer is booked on both accounts, but it is one payment. */
function withoutSecondSide(payments: RecurringPayment[]): RecurringPayment[] {
  const isOtherSide = (incoming: RecurringPayment) =>
    payments.some(
      (payment) =>
        payment.direction === Direction.Out &&
        payment.account === incoming.other_account &&
        payment.other_account === incoming.account &&
        payment.interval_months === incoming.interval_months &&
        payment.amount === incoming.amount
    );
  return payments.filter(
    (payment) => payment.direction === Direction.Out || !isOtherSide(payment)
  );
}

/** Everything that comes back. What is not in the plan comes first, because it asks for a decision. */
export default function RecurringTable({
  payments,
  ...actions
}: RecurringTableProps) {
  const [showsEnded, setShowsEnded] = useState(false);
  const active = payments.filter((payment) => !isEnded(payment));
  const unplanned = active.filter((payment) => !isPlanned(payment));
  const notPlanned = unplanned
    .filter((payment) => !payment.own_transfer)
    .sort((a, b) => b.per_month - a.per_month);
  const own = withoutSecondSide(active).filter(
    (payment) => !isPlanned(payment) && payment.own_transfer
  );
  const ended = withoutSecondSide(payments.filter(isEnded));
  return (
    <div className="@container">
      <table className="w-full border-separate border-spacing-0 text-[13px]">
        <ColumnNames />
        <Section
          {...actions}
          payments={notPlanned}
          remark={
            notPlanned.some(({ direction }) => direction === Direction.In)
              ? "Money that others pay back for shared costs needs no item"
              : undefined
          }
          title="Not in your plan"
        />
        <Section
          {...actions}
          payments={active.filter(isPlanned).sort(byNext)}
          title="In your plan"
        />
        <Section
          {...actions}
          payments={own.sort(byNext)}
          remark="Neither income nor spending"
          title="Between your own accounts"
        />
        <Section
          {...actions}
          onToggle={() => setShowsEnded(!showsEnded)}
          open={showsEnded}
          payments={ended}
          remark="Did not come several times"
          title="Ended"
        />
      </table>
    </div>
  );
}

function ColumnNames() {
  const cell =
    "sticky top-14 z-10 border-b bg-card px-2 py-2 font-medium text-muted-foreground text-xs";
  return (
    <thead>
      <tr>
        <th className={cn(cell, "rounded-tl-lg pl-4 text-left")} scope="col">
          Payment
        </th>
        <th className={cn(cell, "text-left")} scope="col">
          Every
        </th>
        <th className={cn(cell, WIDE, "text-right")} scope="col">
          Last
        </th>
        <th className={cn(cell, "text-right")} scope="col">
          Next expected
        </th>
        <th className={cn(cell, "text-right")} scope="col">
          Amount
        </th>
        <th
          className={cn(cell, "rounded-tr-lg pr-4 pl-5 text-left")}
          scope="col"
        >
          In the budget
        </th>
      </tr>
    </thead>
  );
}

interface SectionProps extends RecurringActions {
  /** Only for a section that can be folded */
  onToggle?: () => void;
  open?: boolean;
  payments: RecurringPayment[];
  remark?: ReactNode;
  title: string;
}

function Section({
  onToggle,
  open = true,
  payments,
  remark,
  title,
  ...actions
}: SectionProps) {
  if (payments.length === 0) {
    return null;
  }
  const cell = "border-y bg-muted/70 px-2 py-1.5";
  const name = `${title} (${payments.length})`;
  return (
    <tbody>
      <tr>
        <th
          className={cn(cell, "pl-4 text-left font-semibold")}
          colSpan={6}
          scope="rowgroup"
        >
          <span className="flex flex-wrap items-center gap-x-4">
            {onToggle ? (
              <button
                aria-expanded={open}
                className="flex items-center gap-1.5 rounded-sm outline-none focus-visible:ring-2 focus-visible:ring-ring"
                onClick={onToggle}
                type="button"
              >
                <Chevron open={open} />
                {name}
              </button>
            ) : (
              name
            )}
            {remark && (
              <span className="font-normal text-muted-foreground text-xs">
                {remark}
              </span>
            )}
          </span>
        </th>
      </tr>
      {open &&
        payments.map((payment) => (
          <PaymentRows
            key={payment.transactions[0]}
            payment={payment}
            {...actions}
          />
        ))}
    </tbody>
  );
}

function Chevron({ open }: { open: boolean }) {
  return (
    <ChevronRight
      aria-hidden
      className={cn(
        "size-3.5 shrink-0 text-muted-foreground transition-transform",
        open && "rotate-90"
      )}
    />
  );
}

/** A payment; it opens to show the transactions it was recognised from. */
function PaymentRows({
  payment,
  ...actions
}: RecurringActions & { payment: RecurringPayment }) {
  const [open, setOpen] = useState(false);
  const cell = "border-b border-border/60 px-2 py-1.5 align-top";
  const isTransfer = payment.own_transfer && payment.other_account;
  const toggle = (event: MouseEvent) => {
    // the other buttons in the row do something else
    const button = (event.target as Element).closest("button");
    if (!button || button.hasAttribute("aria-expanded")) {
      setOpen(!open);
    }
  };
  return (
    <>
      {/* the name is the button, the row only makes it larger */}
      <tr
        className={cn(
          "cursor-pointer hover:bg-accent/70",
          open && "bg-accent/70"
        )}
        onClick={toggle}
      >
        <td className={cn(cell, "pl-3")}>
          <button
            aria-expanded={open}
            className="flex items-start gap-1.5 rounded-sm text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
            type="button"
          >
            <span className="mt-0.5">
              <Chevron open={open} />
            </span>
            <span className="min-w-0 break-words">
              {isTransfer ? <Transfer payment={payment} /> : payment.payee}
              <span className="block text-muted-foreground text-xs">
                {isTransfer ? "Transfer" : payment.account}
              </span>
            </span>
          </button>
        </td>
        <td className={cn(cell)}>{rhythm(payment)}</td>
        <td
          className={cn(
            cell,
            WIDE,
            "whitespace-nowrap text-right text-muted-foreground tabular-nums"
          )}
        >
          {date(payment.last)}
        </td>
        <td className={cn(cell, "text-right tabular-nums")}>
          <Next payment={payment} />
        </td>
        <td className={cn(cell, "text-right")}>
          <PaymentAmount payment={payment} />
        </td>
        <td className={cn(cell, "pr-4 pl-5")}>
          <ItemCell payment={payment} {...actions} />
        </td>
      </tr>
      {open && (
        <tr>
          <td className="border-b bg-muted/40 pt-2 pr-4 pb-3 pl-8" colSpan={6}>
            <Evidence payment={payment} {...actions} />
          </td>
        </tr>
      )}
    </>
  );
}

function Transfer({ payment }: { payment: RecurringPayment }) {
  const [from, to] =
    payment.direction === Direction.Out
      ? [payment.account, payment.other_account]
      : [payment.other_account, payment.account];
  return (
    <span className="inline-flex flex-wrap items-center gap-x-1">
      {from}
      <ArrowRight
        aria-label="to"
        className="size-3 text-muted-foreground"
        role="img"
      />
      {to}
    </span>
  );
}

function Next({ payment }: { payment: RecurringPayment }) {
  if (isEnded(payment)) {
    return <span className="text-muted-foreground">{NOTHING}</span>;
  }
  if (payment.missing_since) {
    return (
      <Status className="text-left" state="warning">
        Late, expected {date(payment.missing_since)}
      </Status>
    );
  }
  return (
    <span className="whitespace-nowrap">{date(payment.next_expected)}</span>
  );
}

function PaymentAmount({ payment }: { payment: RecurringPayment }) {
  const sign = payment.direction === Direction.In ? 1 : -1;
  return (
    <>
      <Amount
        className="font-semibold"
        currency={payment.currency}
        plus
        value={sign * payment.usual_amount}
      />
      {payment.varies && (
        <span className="block text-muted-foreground text-xs">
          on average, last {money(payment.amount, payment.currency)}
        </span>
      )}
      {payment.amount_before !== undefined && !payment.varies && (
        <span className="block text-muted-foreground text-xs">
          was {money(payment.amount_before, payment.currency)} before{" "}
          {date(payment.changed_on)}
        </span>
      )}
    </>
  );
}

function ItemCell({
  onAdd,
  onEditItem,
  payment,
  recognise,
}: RecurringActions & { payment: RecurringPayment }) {
  const item = payment.budget_item;
  if (item) {
    return (
      <>
        <LinkButton className="underline" onClick={() => onEditItem(payment)}>
          {item.name}
        </LinkButton>
        {item.matched_by === MatchedBy.Amount && (
          <span className="block text-muted-foreground text-xs">
            by the amount only
          </span>
        )}
      </>
    );
  }
  if (payment.own_transfer || isEnded(payment)) {
    return null;
  }
  return (
    <div className="flex flex-col items-start gap-1">
      {payment.possible_items.map((possible) => (
        <div key={possible.id}>
          <Button
            className="h-auto min-h-6 whitespace-normal py-0.5 text-left"
            disabled={recognise.busy}
            onClick={() => recognise.recognise(possible, payment)}
            size="xs"
            title={`Stores “${payment.payee}” as what ${possible.name} is recognised by`}
            variant="outline"
          >
            Belongs to {possible.name}
          </Button>
          <span className="block text-muted-foreground text-xs">
            {possible.reason}
          </span>
        </div>
      ))}
      <Button
        aria-label={`Add ${payment.payee} to the budget`}
        onClick={() => onAdd(payment)}
        size="xs"
        variant={payment.possible_items.length > 0 ? "ghost" : "outline"}
      >
        <Plus aria-hidden />
        Add to budget
      </Button>
    </div>
  );
}

function Evidence({
  onEditItem,
  onShowItem,
  payment,
  recognise,
}: RecurringActions & { payment: RecurringPayment }) {
  const item = payment.budget_item;
  return (
    <div className="space-y-2">
      <p>
        {payment.count} payments since {date(payment.first)},{" "}
        {money(payment.per_year, payment.currency)} a year.
        {item && ` It belongs to ${item.name}: ${MATCHED_BY[item.matched_by]}.`}
      </p>
      <Payments
        account={payment.account}
        direction={payment.direction}
        ids={payment.transactions}
        last={payment.last}
      />
      {item && (
        <div className="flex flex-wrap items-center gap-2 pt-1">
          {item.matched_by === MatchedBy.Amount && (
            <Button
              disabled={recognise.busy}
              onClick={() => recognise.recognise(item, payment)}
              size="xs"
              variant="outline"
            >
              That is right: always recognise it by “{payment.payee}”
            </Button>
          )}
          <Button
            onClick={() => onShowItem(item.name)}
            size="xs"
            variant="outline"
          >
            Show all in the list
          </Button>
          <Button
            onClick={() => onEditItem(payment)}
            size="xs"
            variant="outline"
          >
            Not right? Change what it is recognised by
          </Button>
        </div>
      )}
    </div>
  );
}
