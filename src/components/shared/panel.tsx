import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

interface PanelProps {
  /** Buttons at the right end of the title */
  actions?: ReactNode;
  children?: ReactNode;
  className?: string;
  description?: ReactNode;
  /** No padding around the content, for tables that reach the edges */
  flush?: boolean;
  title?: ReactNode;
}

/** A titled box; the pages are made of these. */
export default function Panel({
  actions,
  children,
  className,
  description,
  flush = false,
  title,
}: PanelProps) {
  return (
    <section
      className={cn(
        "flex min-w-0 flex-col rounded-lg border bg-card text-card-foreground",
        className
      )}
    >
      {(title || actions) && (
        <header className="flex min-h-12 flex-wrap items-center justify-between gap-x-4 gap-y-1 px-4 pt-3 pb-2">
          <div className="min-w-0">
            <h2 className="font-semibold text-[15px] leading-6">{title}</h2>
            {description && (
              <p className="text-muted-foreground text-xs">{description}</p>
            )}
          </div>
          {actions && (
            <div className="flex shrink-0 items-center gap-2">{actions}</div>
          )}
        </header>
      )}
      <div className={cn("min-w-0 flex-1", !flush && "px-4 pb-4")}>
        {children}
      </div>
    </section>
  );
}
