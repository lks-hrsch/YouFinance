"use client";

import { ChevronRight } from "lucide-react";
import { useState } from "react";
import LinkButton from "@/components/shared/link-button";
import Panel from "@/components/shared/panel";
import { Button } from "@/components/ui/button";
import { date, euro } from "@/lib/format";
import { every } from "@/lib/labels";
import { cn } from "@/lib/utils";
import type { Candidate, OpenItem } from "@/models/typeshare_definitions";
import Payments from "./payments";
import type { Recognise } from "./recognise";

interface OpenQuestionsProps {
  /** Without those that have a due date: nothing depends on the answer */
  items: OpenItem[];
  onEditItem: (id: number) => void;
  recognise: Recognise;
}

/** Items of the plan whose payments are not known for certain. Without a question there is nothing to see. */
export default function OpenQuestions({
  items,
  onEditItem,
  recognise,
}: OpenQuestionsProps) {
  const asked = items.filter((item) => item.candidates.length > 0);
  const unknown = items.filter((item) => item.candidates.length === 0);
  if (items.length === 0) {
    return null;
  }
  return (
    <Panel
      description="When these items of your plan are due is not known. If you say which payment it is, its payee is stored with the item and the dates come from the transactions."
      title={
        items.length === 1
          ? "1 open question"
          : `${items.length} open questions`
      }
    >
      <ul className="divide-y text-[13px]">
        {asked.map((item) => (
          <li className="space-y-1.5 py-2.5 first:pt-0" key={item.id}>
            <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
              <p>
                <LinkButton
                  className="font-semibold"
                  onClick={() => onEditItem(item.id)}
                >
                  {item.name}
                </LinkButton>
                , {euro(item.amount)} {every(item.interval_months)}:{" "}
                {item.problem}
              </p>
              <Button
                className="text-muted-foreground"
                onClick={() => onEditItem(item.id)}
                size="xs"
                variant="ghost"
              >
                None of these? Enter it by hand
              </Button>
            </div>
            <ul className="space-y-1">
              {item.candidates.map((candidate) => (
                <CandidateRow
                  candidate={candidate}
                  item={item}
                  key={candidate.transactions[0]}
                  recognise={recognise}
                />
              ))}
            </ul>
          </li>
        ))}
        {unknown.map((item) => (
          <li
            className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 py-2 first:pt-0 last:pb-0"
            key={item.id}
          >
            <p>
              <span className="font-semibold">{item.name}</span>,{" "}
              {euro(item.amount)} {every(item.interval_months)}: {item.problem}
            </p>
            <Button
              aria-label={`Enter the due date or the payee of ${item.name}`}
              onClick={() => onEditItem(item.id)}
              size="xs"
              variant="outline"
            >
              Enter due date or payee
            </Button>
          </li>
        ))}
      </ul>
    </Panel>
  );
}

interface CandidateProps {
  candidate: Candidate;
  item: OpenItem;
  recognise: Recognise;
}

/** A payment that could be it, with what speaks for it. */
function CandidateRow({ candidate, item, recognise }: CandidateProps) {
  const [open, setOpen] = useState(false);
  const often = candidate.interval_months
    ? `${every(candidate.interval_months)}, last ${date(candidate.last)}`
    : `on ${date(candidate.last)}`;
  return (
    <li className="rounded-md bg-muted/50">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 px-2 py-1.5">
        <button
          aria-expanded={open}
          className="flex min-w-0 flex-1 basis-72 items-start gap-1.5 rounded-sm text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
          onClick={() => setOpen(!open)}
          type="button"
        >
          <ChevronRight
            aria-hidden
            className={cn(
              "mt-0.5 size-3.5 shrink-0 text-muted-foreground transition-transform",
              open && "rotate-90"
            )}
          />
          <span className="min-w-0 break-words">
            <span className="font-medium">{candidate.payee}</span>,{" "}
            {euro(candidate.amount)} {often}
            <span className="block text-muted-foreground text-xs">
              {candidate.account} · {candidate.reason}
            </span>
          </span>
        </button>
        <ConfirmButton
          candidate={candidate}
          item={item}
          recognise={recognise}
        />
      </div>
      {open && (
        <div className="border-t px-8 py-2">
          <Payments
            account={candidate.account}
            ids={candidate.transactions}
            last={candidate.last}
          />
        </div>
      )}
    </li>
  );
}

export function ConfirmButton({
  candidate,
  item,
  recognise,
}: {
  candidate: Candidate;
  item: Pick<OpenItem, "id" | "name">;
  recognise: Recognise;
}) {
  return (
    <Button
      aria-label={`Yes, ${candidate.payee} is ${item.name}`}
      disabled={recognise.busy}
      onClick={() => recognise.recognise(item, candidate)}
      size="xs"
      title={`Stores “${candidate.payee}” as what ${item.name} is recognised by`}
    >
      Yes, that is it
    </Button>
  );
}
