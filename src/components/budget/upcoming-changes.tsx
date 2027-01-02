import Amount from "@/components/shared/amount";
import LinkButton from "@/components/shared/link-button";
import Panel from "@/components/shared/panel";
import { Empty } from "@/components/shared/states";
import { date } from "@/lib/format";
import type { BudgetChange, Day } from "@/models/typeshare_definitions";

interface UpcomingChangesProps {
  changes: BudgetChange[];
  /** With a day on which the item applies */
  onEditItem: (id: number, day: Day) => void;
}

export default function UpcomingChanges({
  changes,
  onEditItem,
}: UpcomingChangesProps) {
  return (
    <Panel title="Upcoming changes">
      {changes.length === 0 ? (
        <Empty>Nothing starts or ends after this month.</Empty>
      ) : (
        <ul className="space-y-1.5 text-[13px]">
          {changes.map((change) => (
            <li
              className="flex items-baseline justify-between gap-3"
              key={`${change.id} ${change.date}`}
            >
              <span className="min-w-0">
                <LinkButton onClick={() => onEditItem(change.id, change.date)}>
                  {change.name}
                </LinkButton>{" "}
                <span className="text-muted-foreground">
                  {change.starts ? "from" : "until"} {date(change.date)}
                </span>
              </span>
              <Amount className="font-medium" value={change.monthly_share} />
            </li>
          ))}
        </ul>
      )}
    </Panel>
  );
}
