import Amount from "@/components/shared/amount";
import Meter from "@/components/shared/meter";
import Panel from "@/components/shared/panel";
import { Empty } from "@/components/shared/states";
import Status from "@/components/shared/status";
import { euro, months, percent } from "@/lib/format";
import { cn } from "@/lib/utils";
import type { EmergencyFundView } from "@/models/typeshare_definitions";

/** How long the money lasts without income, and what it consists of. */
export default function EmergencyFund({ fund }: { fund: EmergencyFundView }) {
  return (
    <Panel
      description={`For ${euro(fund.monthly_need)} a month that go on without income`}
      title="Emergency fund"
    >
      <div className="grid gap-6 sm:grid-cols-2">
        <div className="space-y-4">
          <div>
            <p className="font-semibold text-2xl">{months(fund.months)}</p>
            <p className="text-muted-foreground text-sm">
              covered by {euro(fund.amount)}
            </p>
            <Target fund={fund} />
          </div>
          <div className="text-[13px]">
            <h3 className="mb-1 font-semibold">Consists of</h3>
            {fund.sources.length === 0 ? (
              <Empty>
                Mark the accounts that belong to it under “Accounts”.
              </Empty>
            ) : (
              <ul className="space-y-1">
                {fund.sources.map((source) => (
                  <li className="flex justify-between gap-4" key={source.label}>
                    <span>{source.label}</span>
                    <Amount className="font-medium" value={source.amount} />
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
        {fund.steps.length > 0 && <Steps fund={fund} />}
      </div>
    </Panel>
  );
}

function Target({ fund }: { fund: EmergencyFundView }) {
  if (fund.target_months === undefined) {
    return (
      <p className="mt-2 text-muted-foreground text-sm">
        No target set, see Settings.
      </p>
    );
  }
  return (
    <Status
      className="mt-2 text-sm"
      state={fund.months >= fund.target_months ? "good" : "info"}
    >
      {fund.months >= fund.target_months ? "Target reached: " : "Target: "}
      {months(fund.target_months)} or {euro(fund.target_amount)}
    </Status>
  );
}

function Steps({ fund }: { fund: EmergencyFundView }) {
  return (
    <table className="w-full self-start text-[13px]">
      <thead className="text-muted-foreground text-xs">
        <tr>
          <th className="pb-1 text-left font-medium" scope="col">
            For
          </th>
          <th className="pb-1 text-right font-medium" scope="col">
            Needed
          </th>
          <th className="w-[42%] pb-1 pl-4 text-left font-medium" scope="col">
            Filled
          </th>
        </tr>
      </thead>
      <tbody>
        {fund.steps.map((step) => (
          <tr
            className={cn(
              step.months === fund.target_months && "bg-muted font-semibold"
            )}
            key={step.months}
          >
            <td className="whitespace-nowrap py-0.5">{months(step.months)}</td>
            <td className="py-0.5 text-right">
              <Amount value={step.amount} />
            </td>
            <td className="py-0.5 pl-4">
              <span className="flex items-center gap-2">
                <Meter
                  label={`${months(step.months)}: filled`}
                  state={step.filled >= 1 ? "good" : "normal"}
                  value={step.filled}
                />
                <span className="w-10 shrink-0 text-right tabular-nums">
                  {percent(step.filled, 0)}
                </span>
              </span>
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
