import { euro, roundEuro } from "@/lib/format";
import { cn } from "@/lib/utils";
import type { Money } from "@/models/typeshare_definitions";

export interface Part {
  amount: Money;
  /** Background class of the block */
  color: string;
  /** Near-black text, for yellow and grey blocks */
  dark?: boolean;
  label: string;
}

interface SplitBarProps {
  /** What the whole is, for screen readers */
  label: string;
  parts: Part[];
}

/** One whole, split into its parts. Blocks too narrow for their amount leave it to the legend. */
export default function SplitBar({ label, parts }: SplitBarProps) {
  const shown = parts.filter((part) => part.amount > 0);
  const whole = shown.reduce((sum, part) => sum + part.amount, 0);
  return (
    <figure aria-label={label}>
      <div className="flex h-7 gap-0.5">
        {shown.map((part) => (
          <div
            className={cn(
              "@container flex min-w-1 items-center overflow-hidden rounded-[4px]",
              part.color,
              part.dark ? "text-[#0b0b0b]" : "text-white"
            )}
            key={part.label}
            style={{ flex: `${part.amount / whole} 1 0` }}
            title={`${part.label}: ${euro(part.amount)}`}
          >
            <span className="@min-[4rem]:inline hidden px-2 font-medium text-xs">
              {roundEuro(part.amount)}
            </span>
          </div>
        ))}
      </div>
      <figcaption className="mt-3">
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(10.5rem,1fr))] gap-x-6 gap-y-1 text-[13px]">
          {parts.map((part) => (
            <li className="flex items-baseline gap-2" key={part.label}>
              <span
                aria-hidden
                className={cn("size-2.5 shrink-0 rounded-[3px]", part.color)}
              />
              <span className="text-muted-foreground">{part.label}</span>
              <span className="ml-auto font-medium tabular-nums">
                {euro(part.amount)}
              </span>
            </li>
          ))}
        </ul>
      </figcaption>
    </figure>
  );
}
