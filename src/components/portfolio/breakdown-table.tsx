"use client";

import { ChevronRight, CircleDashed } from "lucide-react";
import { useState } from "react";
import Amount from "@/components/shared/amount";
import { Empty } from "@/components/shared/states";
import { Button } from "@/components/ui/button";
import { euro, plain, share } from "@/lib/format";
import { cn } from "@/lib/utils";
import {
  BreakdownBy,
  type BreakdownRow,
  type BreakdownSource,
  type BreakdownView,
} from "@/models/typeshare_definitions";

interface BreakdownTableProps {
  breakdown: BreakdownView;
  onMore: () => void;
  search: string;
}

const COLUMN: Record<BreakdownBy, string> = {
  [BreakdownBy.Company]: "Company",
  [BreakdownBy.Fund]: "Fund or security",
  [BreakdownBy.Country]: "Country",
  [BreakdownBy.Sector]: "Sector",
  [BreakdownBy.AssetClass]: "Asset class",
};

/** Two companies can have the same name and no ISIN, so entries with the same key are numbered. */
function withKeys<Entry>(entries: Entry[], keyOf: (entry: Entry) => string) {
  const seen = new Map<string, number>();
  return entries.map((entry) => {
    const key = keyOf(entry);
    const count = seen.get(key) ?? 0;
    seen.set(key, count + 1);
    return { entry, key: `${key} ${count}` };
  });
}

/** What is owned, to the cent. A row opens to show where the money comes from. */
export default function BreakdownTable({
  breakdown,
  onMore,
  search,
}: BreakdownTableProps) {
  const { rows } = breakdown;
  const head =
    "sticky top-14 z-10 border-b bg-card px-2 py-2 font-medium text-muted-foreground text-xs";
  if (rows.length === 0) {
    return (
      <div className="px-4 pb-3">
        <Empty>
          {search
            ? `Nothing in the portfolio matches “${search}”.`
            : "No positions yet. Import a plan file, or let your agent enter them."}
        </Empty>
      </div>
    );
  }
  const largest = Math.max(...rows.map((row) => row.share), 0);
  return (
    <>
      <table className="w-full border-separate border-spacing-0 text-[13px]">
        <thead>
          <tr>
            <th className={cn(head, "pl-4 text-left")} scope="col">
              {COLUMN[breakdown.by]}
            </th>
            <th className={cn(head, "text-right")} scope="col">
              Amount
            </th>
            <th className={cn(head, "w-[30%] pl-5 text-left")} scope="col">
              Share
            </th>
            <th className={cn(head, "pr-4 text-right")} scope="col">
              Sources
            </th>
          </tr>
        </thead>
        {withKeys(rows, (row) => `${row.isin} ${row.name}`).map(
          ({ entry, key }) => (
            <Row key={key} largest={largest} row={entry} />
          )
        )}
      </table>
      {breakdown.rest !== 0 && (
        <div className="flex items-center justify-between gap-4 border-t px-4 py-2 text-[13px]">
          <span className="text-muted-foreground">
            The other rows add up to{" "}
            <Amount
              className="font-medium text-foreground"
              value={breakdown.rest}
            />
          </span>
          <Button onClick={onMore} size="sm" variant="outline">
            Show more
          </Button>
        </div>
      )}
    </>
  );
}

function Row({ largest, row }: { largest: number; row: BreakdownRow }) {
  const [open, setOpen] = useState(false);
  const cell = "border-b border-border/60 px-2 py-1.5";
  const remarks = [row.ticker, row.country, row.sector].filter(Boolean);
  // what is owed has no bar
  const width = row.share > 0 ? (row.share / largest) * 100 : 0;
  return (
    <tbody>
      {/* the name is the button, the row only makes it larger */}
      <tr
        className={cn(
          "cursor-pointer hover:bg-accent/70",
          open && "bg-accent/70"
        )}
        onClick={() => setOpen(!open)}
      >
        <td className={cn(cell, "pl-3")}>
          <button
            aria-expanded={open}
            className="flex items-start gap-1.5 rounded-sm text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
            type="button"
          >
            <ChevronRight
              aria-hidden
              className={cn(
                "mt-0.5 size-3.5 shrink-0 text-muted-foreground transition-transform",
                open && "rotate-90"
              )}
            />
            <span>
              <span className={cn(row.unresolved && "text-muted-foreground")}>
                {row.name}
              </span>
              {row.unresolved && (
                <span className="ml-2 inline-flex items-center gap-1 rounded-full border border-dashed px-1.5 text-[11px] text-muted-foreground">
                  <CircleDashed aria-hidden className="size-3" />
                  not broken down
                </span>
              )}
              {remarks.length > 0 && (
                <span className="block text-muted-foreground text-xs">
                  {remarks.join(" · ")}
                </span>
              )}
            </span>
          </button>
        </td>
        <td className={cn(cell, "text-right font-semibold")}>
          <Amount value={row.amount} />
        </td>
        <td className={cn(cell, "pl-5")}>
          <span className="flex items-center gap-2">
            <span className="w-14 shrink-0 text-right tabular-nums">
              {share(row.share, 2)}
            </span>
            <span className="h-2 min-w-0 flex-1">
              <span
                className={cn(
                  "block h-full rounded-r-[4px]",
                  row.unresolved ? "bg-chart-rest" : "bg-chart-1"
                )}
                style={{ width: `${width}%` }}
              />
            </span>
          </span>
        </td>
        <td
          className={cn(
            cell,
            "pr-4 text-right text-muted-foreground tabular-nums"
          )}
        >
          {row.sources.length}
        </td>
      </tr>
      {open && (
        <tr>
          <td className="border-b bg-muted/40 py-2 pr-4 pl-8" colSpan={4}>
            <Sources isin={row.isin} sources={row.sources} />
          </td>
        </tr>
      )}
    </tbody>
  );
}

function Sources({
  isin,
  sources,
}: {
  isin?: string;
  sources: BreakdownSource[];
}) {
  return (
    <>
      <ul className="space-y-1">
        {withKeys(
          sources,
          (source) =>
            `${source.name} ${source.direct} ${source.listed_as} ${source.weight}`
        ).map(({ entry: source, key }) => (
          <li
            className="grid grid-cols-[minmax(0,1fr)_7rem_minmax(8rem,12rem)] gap-4"
            key={key}
          >
            <span className="min-w-0">
              {source.direct ? "Held directly" : source.name}
              {source.direct && source.name && (
                <span className="text-muted-foreground"> · {source.name}</span>
              )}
              {source.listed_as && (
                <span className="text-muted-foreground">
                  {" "}
                  as {source.listed_as}
                </span>
              )}
            </span>
            <Amount className="text-right font-medium" value={source.amount} />
            <span className="text-muted-foreground tabular-nums">
              {source.weight !== undefined &&
                `${share(source.weight, 2)} of the fund`}
            </span>
          </li>
        ))}
      </ul>
      {isin && (
        <p className="mt-1.5 text-muted-foreground text-xs">ISIN {isin}</p>
      )}
    </>
  );
}

/** What is counted in the table, said in words. */
export function rowsShown(breakdown: BreakdownView, search: string): string {
  const { found_count, found_total, row_count, rows } = breakdown;
  const found = search
    ? `${plain(found_count)} of ${plain(row_count)} rows match`
    : `${plain(found_count)} rows`;
  const cut =
    rows.length < found_count
      ? `, the ${plain(rows.length)} largest are shown`
      : "";
  return `${found}, ${euro(found_total)} in total${cut}`;
}
