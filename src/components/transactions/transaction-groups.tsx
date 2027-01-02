import Amount from "@/components/shared/amount";
import LinkButton from "@/components/shared/link-button";
import { longMonth, plain } from "@/lib/format";
import { cn } from "@/lib/utils";
import {
  TransactionGroupBy,
  type TransactionsView,
} from "@/models/typeshare_definitions";

/** What the tool calls the transactions without an item */
const NOT_PLANNED = "not in the plan";

const COLUMN: Record<TransactionGroupBy, string> = {
  [TransactionGroupBy.Month]: "Month",
  [TransactionGroupBy.Counterparty]: "From or to",
  [TransactionGroupBy.BudgetItem]: "Budget item",
};

interface TransactionGroupsProps {
  by: TransactionGroupBy;
  /** Show the transactions of a group */
  onOpen: (label: string) => void;
  view: TransactionsView;
}

export default function TransactionGroups({
  by,
  onOpen,
  view,
}: TransactionGroupsProps) {
  const head =
    "sticky top-14 z-10 border-b bg-card px-2 py-2 font-medium text-muted-foreground text-xs";
  const cell = "border-b border-border/60 px-2 py-1.5";
  const byMonth = by === TransactionGroupBy.Month;
  // the newest month first, otherwise the largest amounts
  const groups = byMonth ? [...view.groups].reverse() : view.groups;
  return (
    <>
      <table className="w-full border-separate border-spacing-0 text-[13px]">
        <thead>
          <tr>
            <th
              className={cn(head, "rounded-tl-lg pl-4 text-left")}
              scope="col"
            >
              {COLUMN[by]}
            </th>
            <th className={cn(head, "text-right")} scope="col">
              Transactions
            </th>
            <th className={cn(head, "text-right")} scope="col">
              Out
            </th>
            <th className={cn(head, "text-right")} scope="col">
              In
            </th>
            <th
              className={cn(head, "rounded-tr-lg pr-4 text-right")}
              scope="col"
            >
              In minus out
            </th>
          </tr>
        </thead>
        <tbody>
          {groups.map(({ label, total }) => (
            <tr key={label}>
              <td className={cn(cell, "pl-4")}>
                {label === NOT_PLANNED ? (
                  <span className="text-muted-foreground">Not in the plan</span>
                ) : (
                  <LinkButton onClick={() => onOpen(label)}>
                    {byMonth ? longMonth(label) : label || "Without a name"}
                  </LinkButton>
                )}
              </td>
              <td
                className={cn(
                  cell,
                  "text-right text-muted-foreground tabular-nums"
                )}
              >
                {plain(total.count)}
              </td>
              <td className={cn(cell, "text-right font-medium")}>
                {total.money_out > 0 && <Amount value={total.money_out} />}
              </td>
              <td className={cn(cell, "text-right font-medium")}>
                {total.money_in > 0 && <Amount value={total.money_in} />}
              </td>
              <td className={cn(cell, "pr-4 text-right text-muted-foreground")}>
                <Amount value={total.net} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {view.more_groups > 0 && (
        <p className="px-4 py-2 text-[13px] text-muted-foreground">
          and {plain(view.more_groups)} with smaller amounts
        </p>
      )}
    </>
  );
}
