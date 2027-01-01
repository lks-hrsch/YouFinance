import { euro, roundEuro } from "@/lib/format";
import { cn } from "@/lib/utils";
import type { Money } from "@/models/typeshare_definitions";

interface AmountProps {
  className?: string;
  /** Without cents, for large figures */
  rounded?: boolean;
  /** Show a negative amount in red; only where it is bad news */
  signal?: boolean;
  value?: Money;
}

/** An amount that lines up with the amounts above and below it. */
export default function Amount({
  className,
  rounded = false,
  signal = false,
  value,
}: AmountProps) {
  return (
    <span
      className={cn(
        "whitespace-nowrap tabular-nums",
        signal && value < 0 && "text-critical-text",
        className
      )}
    >
      {rounded ? roundEuro(value) : euro(value)}
    </span>
  );
}
