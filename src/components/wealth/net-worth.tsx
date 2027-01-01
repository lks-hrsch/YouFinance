import Amount from "@/components/shared/amount";
import Panel from "@/components/shared/panel";
import Status from "@/components/shared/status";
import { date, euro } from "@/lib/format";
import type { Money, WealthView } from "@/models/typeshare_definitions";

/** Nobody updates the value of things, so it says how old it is. */
function valued(wealth: WealthView): string {
  const days = wealth.asset_list.map((asset) => asset.as_of).sort();
  const oldest = date(days[0]);
  return days[0] === days.at(-1)
    ? `at the value you entered on ${oldest}`
    : `at the values you entered, the oldest on ${oldest}`;
}

/** Net worth and the sum it comes from. */
export default function NetWorth({ wealth }: { wealth: WealthView }) {
  const parts: { amount: Money; label: string; note: string }[] = [
    { amount: wealth.portfolio, label: "Portfolio", note: "depots, crypto" },
    {
      amount: wealth.liquid,
      label: "Available money",
      note: "savings, cash",
    },
    { amount: wealth.assets, label: "Things", note: valued(wealth) },
    { amount: wealth.other, label: "Other", note: "" },
    { amount: -wealth.debts, label: "Debts", note: "loans" },
  ];
  return (
    <Panel
      description={`On ${date(wealth.date)}, without joint accounts`}
      title="Net worth"
    >
      <p className="mb-4 font-semibold text-4xl tracking-tight">
        {euro(wealth.net_worth)}
      </p>
      <dl className="space-y-1.5 text-[13px]">
        {parts
          .filter((part) => part.amount !== 0)
          .map((part) => (
            <div className="flex justify-between gap-4" key={part.label}>
              <dt>
                {part.label}{" "}
                <span className="text-muted-foreground text-xs">
                  {part.note}
                </span>
              </dt>
              <dd className="font-medium">
                <Amount value={part.amount} />
              </dd>
            </div>
          ))}
      </dl>
      <div className="mt-4 space-y-1 text-muted-foreground text-xs">
        {wealth.without_balance.length > 0 && (
          <Status state="info">
            No balance yet: {wealth.without_balance.join(", ")}
          </Status>
        )}
        {wealth.outdated.length > 0 && (
          <Status state="info">
            Older than 35 days:{" "}
            {wealth.outdated
              .map(
                ({ balance_date, name }) => `${name} (${date(balance_date)})`
              )
              .join(", ")}
          </Status>
        )}
      </div>
    </Panel>
  );
}
