import { CircleCheck, Info, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

const STATES = {
  good: { icon: CircleCheck, icon_class: "text-good" },
  bad: { icon: TriangleAlert, icon_class: "text-critical" },
  warning: { icon: TriangleAlert, icon_class: "text-warning" },
  info: { icon: Info, icon_class: "text-chart-1" },
};

interface StatusProps {
  children: ReactNode;
  className?: string;
  state: keyof typeof STATES;
}

/** An icon and words, so that the state never depends on the colour alone. */
export default function Status({ children, className, state }: StatusProps) {
  const { icon: Icon, icon_class } = STATES[state];
  return (
    <span className={cn("inline-flex items-start gap-1.5", className)}>
      <Icon
        aria-hidden
        className={cn("mt-[0.15em] size-[1.1em] shrink-0", icon_class)}
      />
      <span className="min-w-0">{children}</span>
    </span>
  );
}
