"use client";

import { useId, useState } from "react";
import { NativeSelect } from "@/components/ui/native-select";
import { addMonths, longMonth, today } from "@/lib/format";
import { cn } from "@/lib/utils";
import type { BudgetItem, Day } from "@/models/typeshare_definitions";

const PAST_MONTHS = 6;
const COMING_MONTHS = 12;

/** The days from which this version of an item can change: its own start, or the first day of a later month. */
export function changeDays(
  { valid_from: start, valid_to: end }: Partial<BudgetItem>,
  /** A day that has to be among them, even if it is long ago */
  since?: Day
): Day[] {
  const usual = addMonths(today().slice(0, 7), -PAST_MONTHS);
  const earliest = since?.slice(0, 7) < usual ? since.slice(0, 7) : usual;
  const startIsNear = start >= `${earliest}-01`;
  const from = startIsNear ? start.slice(0, 7) : earliest;
  const until = addMonths(
    from > usual ? from : usual,
    PAST_MONTHS + COMING_MONTHS
  );
  const firstDays: Day[] = [];
  for (let month = from; month < until; month = addMonths(month, 1)) {
    const day = `${month}-01`;
    if (!(day <= start || day > end)) {
      firstDays.push(day);
    }
  }
  return startIsNear ? [start, ...firstDays] : firstDays;
}

/** A new price usually starts next month, one that is still to come with its own first day. */
export function usualChange(days: Day[]): Day | undefined {
  return days.find((day) => day > today()) ?? days.at(-1);
}

/** The change that was booked first on a day starts with its month, or with this version of the item. */
export function changeOn(days: Day[], since: Day): Day | undefined {
  return days.findLast((day) => day <= since) ?? days[0];
}

interface ChangeFromProps {
  /** The amount so far */
  before: string;
  className?: string;
  days: Day[];
  onChange: (from?: Day) => void;
  /** First day of this version */
  start?: Day;
  /** Missing: correct it everywhere */
  value?: Day;
}

/** A new price starts with a month, a typing error was always wrong. */
export default function ChangeFrom({
  before,
  className,
  days,
  onChange,
  start,
  value,
}: ChangeFromProps) {
  const name = useId();
  const [day, setDay] = useState(value ?? usualChange(days));
  return (
    <fieldset
      className={cn(
        "rounded-md border border-chart-1/30 bg-chart-1/5 px-3 pt-2 pb-3 text-sm",
        className
      )}
    >
      <legend className="sr-only">From when?</legend>
      <p aria-hidden className="mb-2 font-medium">
        From when?
      </p>
      <div className="space-y-2">
        {days.length > 0 && (
          <div className="flex flex-wrap items-center gap-2">
            <label className="flex items-center gap-2">
              <input
                checked={value !== undefined}
                className="accent-primary"
                name={name}
                onChange={() => onChange(day)}
                type="radio"
              />
              It changes from
            </label>
            <div className="w-44">
              <NativeSelect
                aria-label="First month with the new amount"
                className="h-8 bg-background"
                disabled={value === undefined}
                onChange={(event) => {
                  setDay(event.target.value);
                  onChange(event.target.value);
                }}
                value={day}
              >
                {days.map((firstDay) => (
                  <option key={firstDay} value={firstDay}>
                    {longMonth(firstDay.slice(0, 7))}
                  </option>
                ))}
              </NativeSelect>
            </div>
            <span className="text-muted-foreground">
              {day === start
                ? `so ${before} never applies`
                : `earlier months keep ${before}`}
            </span>
          </div>
        )}
        <label className="flex items-center gap-2">
          <input
            checked={value === undefined}
            className="accent-primary"
            name={name}
            onChange={() => onChange(undefined)}
            type="radio"
          />
          It was wrong: correct it in all months with {before}
        </label>
      </div>
    </fieldset>
  );
}
