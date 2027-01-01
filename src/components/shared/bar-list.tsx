import type { ReactNode } from "react";
import { share } from "@/lib/format";
import type { Slice } from "@/models/typeshare_definitions";
import Amount from "./amount";

interface BarListProps {
  /** What to show if there is nothing to compare */
  empty: ReactNode;
  slices: Slice[];
}

/** Amounts as bars with a common baseline; every bar carries its figures, so there is no axis. */
export default function BarList({ empty, slices }: BarListProps) {
  if (slices.length === 0) {
    return <p className="py-2 text-muted-foreground text-sm">{empty}</p>;
  }
  const largest = Math.max(...slices.map((slice) => slice.amount), 0);
  return (
    <ul className="space-y-1.5 text-[13px]">
      {slices.map((slice) => (
        <li
          className="grid grid-cols-[6.5rem_minmax(2rem,1fr)_5.5rem_3.25rem] items-center gap-2"
          key={slice.label}
        >
          <span className="hyphens-auto break-words leading-tight first-letter:uppercase">
            {slice.label}
          </span>
          <span
            className="h-3 rounded-r-[4px] bg-chart-1"
            style={{
              width: `${largest > 0 ? (Math.max(slice.amount, 0) / largest) * 100 : 0}%`,
            }}
          />
          <Amount className="text-right font-medium" value={slice.amount} />
          <span className="text-right text-muted-foreground tabular-nums">
            {share(slice.share)}
          </span>
        </li>
      ))}
    </ul>
  );
}
