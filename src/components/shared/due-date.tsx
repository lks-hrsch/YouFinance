import { Landmark } from "lucide-react";
import { date, euro } from "@/lib/format";
import type { Booked, Day } from "@/models/typeshare_definitions";

interface DueDateProps {
  /** The last payment, as far as it is known here */
  booked?: Booked;
  day?: Day;
  /** Nobody entered it */
  fromTransactions: boolean;
  /** Leave out this year */
  withoutYear?: number;
}

/** A due date. The sign of a bank says that it was worked out from the transactions. */
export default function DueDate({
  booked,
  day,
  fromTransactions,
  withoutYear,
}: DueDateProps) {
  if (!(fromTransactions && day)) {
    return date(day, withoutYear);
  }
  const last = booked
    ? `, last ${date(booked.last)}: ${euro(booked.amount)}, ${booked.payee}`
    : "";
  const rough = booked?.due_is_rough
    ? ". Booked only once so far, so the next one can come weeks earlier"
    : "";
  return (
    <span
      className="inline-flex items-center gap-1"
      title={`From the transactions${last}${rough}`}
    >
      <Landmark aria-hidden className="size-3 opacity-70" />
      {rough && "about "}
      {date(day, withoutYear)}
      <span className="sr-only">, from the transactions{rough}</span>
    </span>
  );
}
