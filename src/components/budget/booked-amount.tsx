"use client";

import { useState } from "react";
import { AmountField } from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import Status from "@/components/shared/status";
import { Button } from "@/components/ui/button";
import { date, euro, shortMonth } from "@/lib/format";
import { callTool } from "@/lib/tools";
import type {
  Booked,
  BudgetItem,
  BudgetLine,
  Day,
  Money,
} from "@/models/typeshare_definitions";
import ChangeFrom, { changeDays, changeOn } from "./change-from";

/** The plan has the whole bill, but sometimes only my share is booked. */
function wholeBill(item: BudgetItem, booked: Booked): Money {
  return booked.planned_amount === item.amount
    ? booked.amount
    : Math.round(booked.amount * item.split_by * 100) / 100;
}

/** First day with the new amount. Missing: it was never another one, as far as the transactions go back. */
function changedOn({
  changed_on,
  last,
  transactions,
}: Booked): Day | undefined {
  return changed_on ?? (transactions.length === 1 ? last : undefined);
}

/** What the transactions say against the plan, below the item. */
export default function BookedRemark({ line }: { line: BudgetLine }) {
  const [asking, setAsking] = useState(false);
  const { booked, item } = line;
  if (booked?.ended) {
    return (
      <Status state="warning">
        No payment since {date(booked.last)}. If it has ended, open the item and
        end it.
      </Status>
    );
  }
  if (booked?.missing_since) {
    return (
      <Status state="warning">
        Expected on {date(booked.missing_since)}, but not booked
      </Status>
    );
  }
  if (booked?.planned_amount === undefined) {
    return null;
  }
  const since = changedOn(booked);
  const amount = euro(booked.amount);
  return (
    <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
      <Status state="warning">
        The bank books {euro(booked.amount)} instead of{" "}
        {euro(booked.planned_amount)}
        {booked.changed_on && ` since ${date(booked.changed_on)}`}
      </Status>
      <Button
        aria-label={`${item.name}: use ${amount}${since ? ` from ${shortMonth(since.slice(0, 7))}` : ""}`}
        onClick={() => setAsking(true)}
        size="xs"
        variant="outline"
      >
        Use {amount}
        {since && ` from ${shortMonth(since.slice(0, 7))}`}
      </Button>
      {asking && <UseAmount line={line} onClose={() => setAsking(false)} />}
    </span>
  );
}

/** Takes over the amount that is booked, as a change from a month on, so that the months before keep theirs. */
function UseAmount({
  line: { booked, id, item },
  onClose,
}: {
  line: BudgetLine;
  onClose: () => void;
}) {
  const since = changedOn(booked);
  const [days] = useState(() => changeDays(item, since));
  const [from, setFrom] = useState(() => since && changeOn(days, since));
  const [amount, setAmount] = useState(() => wholeBill(item, booked));
  return (
    <FormDialog
      description={`${booked.payee} booked ${euro(booked.amount)} on ${date(booked.last)}, the plan expects ${euro(booked.planned_amount)}.`}
      onClose={onClose}
      onSubmit={() =>
        callTool("set_budget_item", {
          amount,
          // from its first day on it is the same version with another amount
          change_from: from === item.valid_from ? undefined : from,
          id,
        })
      }
      submit="Use this amount"
      title={`New amount for ${item.name}`}
    >
      <AmountField
        className="w-44"
        hint={
          item.split_by > 1
            ? `The whole bill of ${item.split_by} people, in the plan ${euro(item.amount)}`
            : undefined
        }
        label="Amount"
        min={0}
        onChange={setAmount}
        required
        value={amount}
      />
      <ChangeFrom
        before={euro(item.amount)}
        days={days}
        onChange={setFrom}
        start={item.valid_from}
        value={from}
      />
    </FormDialog>
  );
}
