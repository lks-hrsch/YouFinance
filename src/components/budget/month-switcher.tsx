import { ChevronLeft, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { addMonths, longMonth, today } from "@/lib/format";
import type { Month } from "@/models/typeshare_definitions";

interface MonthSwitcherProps {
  month: Month;
  onChange: (month: Month) => void;
}

export default function MonthSwitcher({ month, onChange }: MonthSwitcherProps) {
  const current = today().slice(0, 7);
  return (
    <div className="flex items-center gap-1">
      {month !== current && (
        <Button onClick={() => onChange(current)} size="sm" variant="ghost">
          This month
        </Button>
      )}
      <div className="flex items-center rounded-md border bg-card">
        <Button
          aria-label="Previous month"
          onClick={() => onChange(addMonths(month, -1))}
          size="icon-sm"
          variant="ghost"
        >
          <ChevronLeft aria-hidden />
        </Button>
        <output className="w-32 text-center font-medium text-sm">
          {longMonth(month)}
        </output>
        <Button
          aria-label="Next month"
          onClick={() => onChange(addMonths(month, 1))}
          size="icon-sm"
          variant="ghost"
        >
          <ChevronRight aria-hidden />
        </Button>
      </div>
    </div>
  );
}
