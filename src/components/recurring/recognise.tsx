"use client";

import { X } from "lucide-react";
import { type ReactNode, useState } from "react";
import { ErrorNote } from "@/components/shared/states";
import Status from "@/components/shared/status";
import { Button } from "@/components/ui/button";
import { budgetLines } from "@/lib/budget";
import { date } from "@/lib/format";
import { callTool, errorText } from "@/lib/tools";
import type {
  BudgetLine,
  Candidate,
  OpenItem,
  RecurringPayment,
} from "@/models/typeshare_definitions";

type Item = Pick<OpenItem, "id" | "name">;
type Payment = Pick<Candidate | RecurringPayment, "payee" | "transactions">;

interface Answer {
  /** What the item was recognised by before */
  before?: string;
  item: Item;
  /** What is stored now */
  payee: string;
  /** Missing: the payment was found */
  problem?: string;
  /** What follows from it */
  result?: string;
}

async function lineOf({ id, name }: Item): Promise<BudgetLine> {
  const line = budgetLines(await callTool("budget", {})).find(
    (candidate) => candidate.id === id
  );
  if (!line) {
    throw new Error(
      `${name} is not in the budget of this month any more. It may have been changed in the meantime.`
    );
  }
  return line;
}

/** What was entered before stays as an alternative: it may stand for the payments before a change. */
function payeeWith(payee: string, before?: string): string {
  // a semicolon would separate alternatives
  const added = payee.replaceAll(";", " ").trim();
  return before ? `${before}; ${added}` : added;
}

/** Stores the payee with the item and looks whether the payment is found now. */
async function connect(item: Item, payment: Payment): Promise<Answer> {
  const before = (await lineOf(item)).item.payee;
  const payee = payeeWith(payment.payee, before);
  await callTool("set_budget_item", { id: item.id, payee });
  const answer = { before, item, payee };

  const { booked, next_due } = await lineOf(item);
  if (booked?.transactions.some((id) => payment.transactions.includes(id))) {
    return {
      ...answer,
      result: next_due ? `Next due ${date(next_due)}.` : undefined,
    };
  }
  if (booked) {
    return {
      ...answer,
      problem: `it finds other payments: ${booked.payee}, last ${date(booked.last)}`,
    };
  }
  const { items_without_transactions } = await callTool(
    "recurring_payments",
    {}
  );
  const open = items_without_transactions.find(({ id }) => id === item.id);
  return { ...answer, problem: open?.problem ?? "no payment was found" };
}

export interface Recognise {
  busy: boolean;
  /** What was stored last, with a way back. Belongs to where the answers are given. */
  note: ReactNode;
  recognise: (item: Item, payment: Payment) => void;
}

/** One click says which payment an item of the budget is; what was stored is shown and can be taken back. */
export function useRecognise(): Recognise {
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<Answer>();
  const [error, setError] = useState<string>();

  const run = async (change: () => Promise<Answer | undefined>) => {
    setBusy(true);
    setError(undefined);
    try {
      setAnswer(await change());
    } catch (failure) {
      setAnswer(undefined);
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  };

  const undo = ({ before, item }: Answer) =>
    run(async () => {
      await callTool("set_budget_item", {
        id: item.id,
        payee: before ?? null,
      });
      return undefined;
    });

  return {
    busy,
    note: (
      <Note
        answer={answer}
        busy={busy}
        error={error}
        onClose={() => {
          setAnswer(undefined);
          setError(undefined);
        }}
        onUndo={() => undo(answer)}
      />
    ),
    recognise: (item, payment) => run(() => connect(item, payment)),
  };
}

interface NoteProps {
  answer?: Answer;
  busy: boolean;
  error?: string;
  onClose: () => void;
  onUndo: () => void;
}

/** Stays in view, because the answered question is gone from the page. */
function Note({ answer, busy, error, onClose, onUndo }: NoteProps) {
  return (
    <div className="sticky top-16 z-20 empty:hidden" role="status">
      {error && (
        <div className="rounded-md bg-card shadow-md">
          <ErrorNote message={error} />
        </div>
      )}
      {answer && (
        <div className="flex flex-wrap items-start gap-x-4 gap-y-2 rounded-lg border bg-card px-4 py-2.5 text-sm shadow-md">
          <Status
            className="min-w-0 flex-1 basis-80"
            state={answer.problem ? "warning" : "good"}
          >
            {answer.problem ? "Stored, but not found yet: " : ""}
            {answer.item.name} is now recognised by “{answer.payee}”
            {answer.problem ? `, and ${answer.problem}.` : "."} {answer.result}
          </Status>
          <span className="flex items-center gap-1">
            <Button
              disabled={busy}
              onClick={onUndo}
              size="xs"
              variant="outline"
            >
              Undo
            </Button>
            <Button
              aria-label="Close this message"
              onClick={onClose}
              size="icon-xs"
              variant="ghost"
            >
              <X aria-hidden />
            </Button>
          </span>
        </div>
      )}
    </div>
  );
}
