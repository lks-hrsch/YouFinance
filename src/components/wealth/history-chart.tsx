"use client";

import { useState } from "react";
import LineChart from "@/components/shared/line-chart";
import { Empty } from "@/components/shared/states";
import { Button } from "@/components/ui/button";
import { date, shortMonth } from "@/lib/format";
import type { AccountStart, WealthPoint } from "@/models/typeshare_definitions";

interface HistoryChartProps {
  height?: number;
  history: WealthPoint[];
  /** Only net worth, for a small chart */
  simple?: boolean;
  /** Accounts that are missing before a day */
  unknownBefore?: AccountStart[];
  /** There are things whose past value is not known */
  withoutThings: boolean;
}

/** Months to show, counted back from the latest one */
const SPANS = [
  { label: "1 year", months: 12 },
  { label: "3 years", months: 36 },
  { label: "All", months: Number.POSITIVE_INFINITY },
];

const MAX_NAMES = 3;

/** ": Savings (before 2 Nov 2025) and 3 more", those that are missing the longest first */
function named(accounts: AccountStart[]): string {
  const names = accounts
    .slice(0, MAX_NAMES)
    .map(({ from, name }) => `${name} (before ${date(from)})`);
  const more = accounts.length - names.length;
  return `${names.length > 0 ? ": " : ""}${names.join(", ")}${more > 0 ? ` and ${more} more` : ""}`;
}

/** Net worth at the end of every month. */
export default function HistoryChart({
  height,
  history,
  simple = false,
  unknownBefore = [],
  withoutThings,
}: HistoryChartProps) {
  const [months, setMonths] = useState(Number.POSITIVE_INFINITY);
  if (history.length < 2) {
    return (
      <Empty>
        The line starts with the second month: import transactions, or record
        the balances of your accounts once a month.
      </Empty>
    );
  }
  // a span shows the change since the month before it
  const shown = history.slice(-(months + 1));
  // a span that shows no more than the one before it is no choice
  const spans = SPANS.filter(
    (_, index) => index === 0 || history.length > SPANS[index - 1].months + 1
  );
  const incomplete = shown.filter((point) => point.incomplete);
  const netWorth = {
    area: true,
    color: "var(--chart-1)",
    label: withoutThings ? "Net worth without things" : "Net worth",
    values: shown.map((point) => point.without_assets),
  };
  return (
    <>
      {!simple && spans.length > 1 && (
        <fieldset className="mb-2 flex gap-1">
          <legend className="sr-only">Time span</legend>
          {spans.map((span) => (
            <Button
              aria-pressed={months === span.months}
              key={span.label}
              onClick={() => setMonths(span.months)}
              size="xs"
              variant={months === span.months ? "secondary" : "ghost"}
            >
              {span.label}
            </Button>
          ))}
        </fieldset>
      )}
      <LineChart
        height={height}
        lines={
          simple
            ? [netWorth]
            : [
                netWorth,
                {
                  color: "var(--chart-2)",
                  label: "Portfolio",
                  values: shown.map((point) => point.portfolio),
                },
                {
                  color: "var(--chart-3)",
                  label: "Debts",
                  values: shown.map((point) => point.debts),
                },
              ]
        }
        months={shown.map((point) => point.month)}
        title="Net worth over time"
        uncertain={incomplete.length}
      />
      <div className="mt-1 space-y-1 text-muted-foreground text-xs">
        {withoutThings && (
          <p>
            Without the things you own: what they were worth in the past is not
            known.
          </p>
        )}
        {incomplete.length > 0 && (
          <p>
            Dashed until {shortMonth(incomplete.at(-1).month)}, because the
            balances of some accounts are not known that far back
            {named(unknownBefore)}.
          </p>
        )}
      </div>
    </>
  );
}
