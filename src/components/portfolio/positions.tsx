import { ShieldCheck } from "lucide-react";
import Amount from "@/components/shared/amount";
import Panel from "@/components/shared/panel";
import { Empty } from "@/components/shared/states";
import { date, plain, share } from "@/lib/format";
import { SECURITY_KIND } from "@/lib/labels";
import { cn } from "@/lib/utils";
import type { PositionsView } from "@/models/typeshare_definitions";

/** Funds and shares as bought. */
export default function Positions({ positions }: { positions: PositionsView }) {
  const head = "px-2 py-2 font-medium text-muted-foreground text-xs";
  const cell = "border-t px-2 py-1.5";
  return (
    <Panel
      description="As bought, before funds are broken down"
      flush
      title="Positions"
    >
      {positions.positions.length === 0 ? (
        <div className="px-4 pb-3">
          <Empty>No positions yet.</Empty>
        </div>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full min-w-[44rem] text-[13px]">
            <thead>
              <tr>
                <th className={cn(head, "pl-4 text-left")} scope="col">
                  Name
                </th>
                <th className={cn(head, "text-left")} scope="col">
                  Kind
                </th>
                <th className={cn(head, "text-left")} scope="col">
                  Account
                </th>
                <th className={cn(head, "text-right")} scope="col">
                  Quantity
                </th>
                <th className={cn(head, "text-right")} scope="col">
                  Value
                </th>
                <th className={cn(head, "text-right")} scope="col">
                  Share
                </th>
                <th className={cn(head, "pr-4 text-right")} scope="col">
                  As of
                </th>
              </tr>
            </thead>
            <tbody>
              {positions.positions.map((position) => (
                <tr key={position.id}>
                  <td className={cn(cell, "pl-4")}>
                    <span className="inline-flex items-center gap-1.5">
                      {position.name}
                      {position.emergency_fund && (
                        <ShieldCheck
                          aria-label="Belongs to the emergency fund"
                          className="size-3.5 text-muted-foreground"
                        />
                      )}
                    </span>
                    {position.isin && (
                      <span className="block text-muted-foreground text-xs">
                        {position.isin}
                      </span>
                    )}
                  </td>
                  <td className={cn(cell, "text-muted-foreground")}>
                    {SECURITY_KIND[position.kind]}
                  </td>
                  <td className={cn(cell, "text-muted-foreground")}>
                    {position.account}
                  </td>
                  <td className={cn(cell, "text-right tabular-nums")}>
                    {plain(position.quantity)}
                  </td>
                  <td className={cn(cell, "text-right font-semibold")}>
                    <Amount value={position.value} />
                  </td>
                  <td
                    className={cn(
                      cell,
                      "text-right text-muted-foreground tabular-nums"
                    )}
                  >
                    {share(position.share)}
                  </td>
                  <td
                    className={cn(
                      cell,
                      "whitespace-nowrap pr-4 text-right text-muted-foreground tabular-nums"
                    )}
                  >
                    {date(position.as_of)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Panel>
  );
}
