import { ArrowRight } from "lucide-react";
import Link from "next/link";
import Status from "@/components/shared/status";
import { sentence } from "@/lib/format";
import type { Hint } from "@/models/typeshare_definitions";

/** Hints only name the page. Those about transactions are about payments that come back. */
const TABS: Record<string, string> = {
  transactions: "transactions#recurring",
};

/** What needs attention, each with the page that shows more. */
export default function Hints({ hints }: { hints: Hint[] }) {
  if (hints.length === 0) {
    return null;
  }
  return (
    <ul
      aria-label="Hints"
      className="grid gap-x-8 rounded-lg border bg-card px-4 py-2 text-sm md:grid-cols-2"
    >
      {hints.map((hint) => (
        <li className="py-0.5" key={hint.text}>
          <Link
            className="group flex items-start justify-between gap-3 rounded-sm py-0.5 outline-none focus-visible:ring-2 focus-visible:ring-ring"
            href={`/${TABS[hint.page] ?? hint.page}`}
          >
            <Status state={hint.warning ? "warning" : "info"}>
              {sentence(hint.text)}
            </Status>
            <ArrowRight
              aria-hidden
              className="mt-1 size-3.5 shrink-0 text-muted-foreground transition-transform group-hover:translate-x-0.5"
            />
          </Link>
        </li>
      ))}
    </ul>
  );
}
