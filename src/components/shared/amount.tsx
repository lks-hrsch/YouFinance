import { money, roundEuro } from "@/lib/format";
import { cn } from "@/lib/utils";
import type { Money } from "@/models/typeshare_definitions";

interface AmountProps {
  className?: string;
  /** Default: EUR */
  currency?: string;
  /** Mark money that comes in, where most of it goes out */
  plus?: boolean;
  /** Without cents, for large figures */
  rounded?: boolean;
  /** Show a negative amount in red; only where it is bad news */
  signal?: boolean;
  value?: Money;
}

/** An amount that lines up with the amounts above and below it. */
export default function Amount({
  className,
  currency,
  plus = false,
  rounded = false,
  signal = false,
  value,
}: AmountProps) {
  const comesIn = plus && value > 0;
  return (
    <span
      className={cn(
        "whitespace-nowrap tabular-nums",
        signal && value < 0 && "text-critical-text",
        comesIn && "text-good-text",
        className
      )}
    >
      {comesIn && "+"}
      {rounded ? roundEuro(value) : money(value, currency)}
    </span>
  );
}
