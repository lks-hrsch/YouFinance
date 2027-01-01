"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import SyncButton from "@/components/navigation/sync-button";
import { cn } from "@/lib/utils";

const PAGES = [
  { href: "/", label: "Overview" },
  { href: "/budget", label: "Budget" },
  { href: "/portfolio", label: "Portfolio" },
  { href: "/wealth", label: "Wealth" },
  { href: "/goals", label: "Goals" },
  { href: "/transactions", label: "Transactions" },
  { href: "/settings", label: "Settings" },
];

export default function Navigation() {
  const pathname = usePathname();

  return (
    <nav className="sticky top-0 z-40 flex h-14 items-center gap-1 border-b bg-background px-4">
      <div className="flex min-w-0 flex-1 gap-1 overflow-x-auto p-1">
        {PAGES.map(({ href, label }) => {
          const current =
            href === "/" ? pathname === "/" : pathname.startsWith(href);
          return (
            <Link
              aria-current={current ? "page" : undefined}
              className={cn(
                "rounded-md px-3 py-1.5 font-medium text-sm no-underline outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring",
                current ? "bg-muted text-foreground" : "text-muted-foreground"
              )}
              href={href}
              key={href}
            >
              {label}
            </Link>
          );
        })}
      </div>
      <SyncButton />
    </nav>
  );
}
