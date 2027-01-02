"use client";

import { Table2 } from "lucide-react";
import { type PointerEvent, useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { axisNumber, euro, shortMonth } from "@/lib/format";
import { cn } from "@/lib/utils";
import type { Money, Month } from "@/models/typeshare_definitions";

export interface Line {
  /** Fill the area below; only for the line the chart is about */
  area?: boolean;
  /** CSS colour */
  color: string;
  label: string;
  values: Money[];
}

interface LineChartProps {
  height?: number;
  lines: Line[];
  /** One per point, oldest first; the gaps may differ */
  months: Month[];
  /** What the chart shows, for screen readers */
  title: string;
  /** So many points from the start are drawn dashed, because something is missing in them */
  uncertain?: number;
}

const LEFT = 44;
const RIGHT = 12;
const TOP = 10;
const BOTTOM = 24;
const STEPS = [1, 2, 2.5, 5, 10];
/** From this many months on, the axis names years */
const LONG = 48;
const LABEL_WIDTH = 76;

function monthIndex(month: Month): number {
  const [year, number] = month.split("-").map(Number);
  return year * 12 + number;
}

/** Round numbers from zero (or below) to above the largest value. */
function ticksFor(values: number[]): number[] {
  const bottom = Math.min(...values, 0);
  // a line of zeros needs a scale, too
  const range = Math.max(...values, 0) - bottom || 100;
  const rough = range / 4;
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = power * STEPS.find((factor) => factor * power >= rough);
  const ticks: number[] = [];
  for (
    let tick = Math.floor(bottom / step);
    tick <= Math.ceil((bottom + range) / step);
    tick++
  ) {
    ticks.push(tick * step);
  }
  return ticks;
}

function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const observer = new ResizeObserver(([entry]) =>
      setWidth(entry.contentRect.width)
    );
    observer.observe(ref.current);
    return () => observer.disconnect();
  }, []);
  return { ref, width };
}

/** Lines over time with a crosshair, and the same figures as a table. */
export default function LineChart({
  height = 200,
  lines,
  months,
  title,
  uncertain = 0,
}: LineChartProps) {
  const [asTable, setAsTable] = useState(false);
  return (
    <figure aria-label={title}>
      <div className="mb-1 flex items-center justify-between gap-4">
        <ul className="flex flex-wrap gap-x-5 gap-y-1 text-[13px]">
          {(lines.length > 1 ? lines : []).map((line) => (
            <li className="flex items-center gap-2" key={line.label}>
              <span
                aria-hidden
                className="h-0.5 w-4 rounded-full"
                style={{ background: line.color }}
              />
              <span className="text-muted-foreground">{line.label}</span>
            </li>
          ))}
        </ul>
        <Button
          aria-pressed={asTable}
          className="text-muted-foreground"
          onClick={() => setAsTable(!asTable)}
          size="xs"
          variant="ghost"
        >
          <Table2 aria-hidden />
          {asTable ? "Chart" : "Table"}
        </Button>
      </div>
      {asTable ? (
        <Figures height={height} lines={lines} months={months} />
      ) : (
        <Plot
          height={height}
          lines={lines}
          months={months}
          title={title}
          uncertain={uncertain}
        />
      )}
    </figure>
  );
}

function Figures({
  height,
  lines,
  months,
}: Pick<LineChartProps, "height" | "lines" | "months">) {
  return (
    <div className="overflow-auto" style={{ height }}>
      <table className="w-full text-[13px] tabular-nums">
        <thead className="sticky top-0 bg-card text-muted-foreground text-xs">
          <tr className="border-b">
            <th className="py-1 text-left font-medium">Date</th>
            {lines.map((line) => (
              <th className="py-1 text-right font-medium" key={line.label}>
                {line.label}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {months.map((month, index) => (
            <tr className="border-b last:border-0" key={month}>
              <td className="py-1">{shortMonth(month)}</td>
              {lines.map((line) => (
                <td className="py-1 text-right" key={line.label}>
                  {euro(line.values[index])}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/**
 * Evenly chosen points whose names fit next to each other, counted from the
 * last one. Over a long time these are the first points of the years.
 */
function axisLabels(months: Month[], width: number) {
  const long = monthIndex(months.at(-1)) - monthIndex(months[0]) >= LONG;
  const year = (month: Month) => month.slice(0, 4);
  const points = months
    .map((month, index) => ({
      index,
      name: long ? year(month) : shortMonth(month),
    }))
    .filter(
      ({ index, name }) =>
        !long || (index > 0 && name !== year(months[index - 1]))
    );
  const every = Math.ceil(points.length / Math.max(width / LABEL_WIDTH, 1));
  return points.filter((_, at) => (points.length - 1 - at) % every === 0);
}

function Plot({ height, lines, months, title, uncertain }: LineChartProps) {
  const { ref, width } = useWidth();
  const [active, setActive] = useState<number>();
  const last = months.length - 1;
  const ticks = ticksFor(lines.flatMap((line) => line.values));
  const [bottom, top] = [ticks[0], ticks.at(-1)];
  const plotWidth = Math.max(width - LEFT - RIGHT, 1);
  const plotHeight = height - TOP - BOTTOM;

  const start = monthIndex(months[0]);
  const span = monthIndex(months[last]) - start || 1;
  const x = (index: number) =>
    LEFT + ((monthIndex(months[index]) - start) / span) * plotWidth;
  const y = (value: number) =>
    TOP + (1 - (value - bottom) / (top - bottom)) * plotHeight;
  const path = (values: Money[], from = 0) =>
    values
      .map(
        (value, index) => `${index ? "L" : "M"}${x(from + index)},${y(value)}`
      )
      .join("");

  const follow = (event: PointerEvent<SVGSVGElement>) => {
    const pointer =
      event.clientX - event.currentTarget.getBoundingClientRect().left;
    const distance = (index: number) => Math.abs(x(index) - pointer);
    setActive(
      months.reduce(
        (nearest, _, index) =>
          distance(index) < distance(nearest) ? index : nearest,
        0
      )
    );
  };

  return (
    <div className="relative" ref={ref} style={{ height }}>
      <input
        aria-label={`${title}: point in time`}
        aria-valuetext={
          active === undefined
            ? undefined
            : `${shortMonth(months[active])}: ${lines.map((line) => `${line.label} ${euro(line.values[active])}`).join(", ")}`
        }
        className="peer sr-only"
        max={last}
        min={0}
        onBlur={() => setActive(undefined)}
        onChange={(event) => setActive(Number(event.target.value))}
        onFocus={() => setActive((index) => index ?? last)}
        type="range"
        value={active ?? last}
      />
      <svg
        aria-label={title}
        className="block rounded peer-focus-visible:ring-2 peer-focus-visible:ring-ring"
        height={height}
        onPointerLeave={() => setActive(undefined)}
        onPointerMove={follow}
        role="img"
        width={width}
      >
        {ticks.map((tick) => (
          <g key={tick}>
            <line
              stroke={tick === 0 ? "var(--chart-rest)" : "var(--chart-grid)"}
              x1={LEFT}
              x2={width - RIGHT}
              y1={y(tick)}
              y2={y(tick)}
            />
            <text
              className="fill-muted-foreground text-[11px] tabular-nums"
              dominantBaseline="middle"
              textAnchor="end"
              x={LEFT - 8}
              y={y(tick)}
            >
              {axisNumber(tick, Math.max(top, -bottom))}
            </text>
          </g>
        ))}
        {axisLabels(months, plotWidth).map(({ index, name }) => (
          <text
            className="fill-muted-foreground text-[11px]"
            key={name}
            textAnchor={index === last && last > 0 ? "end" : "middle"}
            x={index === last && last > 0 ? x(index) + RIGHT : x(index)}
            y={height - 6}
          >
            {name}
          </text>
        ))}
        {active !== undefined && (
          <line
            stroke="var(--chart-rest)"
            x1={x(active)}
            x2={x(active)}
            y1={TOP}
            y2={height - BOTTOM}
          />
        )}
        {lines.map(
          (line) =>
            line.area && (
              <path
                d={`${path(line.values)}L${x(last)},${y(Math.max(bottom, 0))}L${x(0)},${y(Math.max(bottom, 0))}Z`}
                fill={line.color}
                fillOpacity={0.1}
                key={line.label}
              />
            )
        )}
        {/* the first line is the one the chart is about, so it lies on top */}
        {[...lines].reverse().map((line) => (
          <g key={line.label}>
            <path
              d={path(line.values.slice(uncertain), uncertain)}
              fill="none"
              stroke={line.color}
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth={2}
            />
            {uncertain > 0 && (
              <path
                d={path(line.values.slice(0, uncertain + 1))}
                fill="none"
                stroke={line.color}
                strokeDasharray="4 4"
                strokeLinejoin="round"
                strokeWidth={2}
              />
            )}
            <circle
              cx={x(active ?? last)}
              cy={y(line.values[active ?? last])}
              fill={line.color}
              r={4}
              stroke="var(--card)"
              strokeWidth={2}
            />
          </g>
        ))}
      </svg>
      {active !== undefined && (
        <Tooltip
          label={shortMonth(months[active])}
          left={x(active)}
          rows={lines.map((line) => ({
            color: line.color,
            label: line.label,
            value: euro(line.values[active]),
          }))}
          width={width}
        />
      )}
    </div>
  );
}

function Tooltip({
  label,
  left,
  rows,
  width,
}: {
  label: string;
  left: number;
  rows: { color: string; label: string; value: string }[];
  width: number;
}) {
  const before = left > width / 2;
  return (
    <div
      className={cn(
        "pointer-events-none absolute top-2 z-10 rounded-md border bg-popover px-3 py-2 text-popover-foreground text-xs shadow-md",
        before && "-translate-x-full"
      )}
      style={{ left: before ? left - 10 : left + 10 }}
    >
      <p className="mb-1 whitespace-nowrap text-muted-foreground">{label}</p>
      {rows.map((row) => (
        <p
          className="flex items-center gap-2 whitespace-nowrap"
          key={row.label}
        >
          <span
            aria-hidden
            className="h-0.5 w-3 rounded-full"
            style={{ background: row.color }}
          />
          <span className="font-semibold tabular-nums">{row.value}</span>
          <span className="text-muted-foreground">{row.label}</span>
        </p>
      ))}
    </div>
  );
}
