import { cn } from "@/lib/utils";

interface MeterProps {
  className?: string;
  /** What is measured, for screen readers */
  label: string;
  state?: "normal" | "good" | "bad";
  /** Between 0 and 1, more is shown as full. Without a figure there is no bar. */
  value?: number;
}

const COLORS = {
  normal: { fill: "bg-chart-1", track: "bg-chart-track" },
  good: { fill: "bg-good", track: "bg-good/20" },
  bad: { fill: "bg-critical", track: "bg-critical/20" },
};

export default function Meter({
  className,
  label,
  state = "normal",
  value,
}: MeterProps) {
  if (!Number.isFinite(value)) {
    return null;
  }
  const filled = Math.min(Math.max(value, 0), 1) * 100;
  return (
    <>
      <meter aria-label={label} className="sr-only" value={filled / 100} />
      <div
        aria-hidden
        className={cn(
          "h-1.5 w-full overflow-hidden rounded-full",
          COLORS[state].track,
          className
        )}
      >
        <div
          className={cn("h-full rounded-full", COLORS[state].fill)}
          style={{ width: `${filled}%` }}
        />
      </div>
    </>
  );
}
