import Link from "next/link";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

interface TileProps {
  children?: ReactNode;
  /** Page that shows more */
  href?: string;
  label: string;
  value: ReactNode;
}

/** One figure with its name and, below, what puts it into perspective. */
export default function Tile({ children, href, label, value }: TileProps) {
  return (
    <div className="relative flex min-w-0 flex-col gap-1 bg-card px-4 py-3">
      <span className="text-muted-foreground text-xs">
        {href ? (
          <Link
            className="outline-none after:absolute after:inset-0 hover:text-foreground focus-visible:after:ring-2 focus-visible:after:ring-ring focus-visible:after:ring-inset"
            href={href}
          >
            {label}
          </Link>
        ) : (
          label
        )}
      </span>
      <span className="whitespace-nowrap font-semibold text-xl tracking-tight">
        {value}
      </span>
      {children && (
        <div className="text-muted-foreground text-xs">{children}</div>
      )}
    </div>
  );
}

/** Tiles side by side, separated by hairlines. */
export function Tiles({
  children,
  className = "grid-cols-2 sm:grid-cols-3 lg:grid-cols-6",
}: {
  children: ReactNode;
  /** Number of columns, so that no tile is missing at the end */
  className?: string;
}) {
  return (
    <div
      className={cn(
        "grid gap-px overflow-hidden rounded-lg border bg-border",
        className
      )}
    >
      {children}
    </div>
  );
}
