import Link from "next/link";
import Meter from "@/components/shared/meter";
import Panel from "@/components/shared/panel";
import Status from "@/components/shared/status";
import { NOTHING, percent, plain, roundEuro } from "@/lib/format";
import { cn } from "@/lib/utils";
import type { FireView } from "@/models/typeshare_definitions";

function whenIndependent(fire: FireView): string {
  if (fire.years_left !== undefined) {
    return `in ${plain(Number(fire.years_left.toFixed(1)))} years, if everything stays as planned`;
  }
  return fire.yearly_expenses > 0
    ? "Not within 60 years with the current savings"
    : "Unknown, because there are no expenses in the budget yet";
}

/** How far the portfolio is from paying for my life. */
export function Fire({ fire }: { fire: FireView }) {
  return (
    <Panel
      description="When the portfolio could pay for the expenses in the budget, in today's money"
      title="Financial independence"
    >
      <div className="space-y-4">
        <div>
          <p className="font-semibold text-2xl">{fire.fire_year ?? NOTHING}</p>
          <p className="text-muted-foreground text-sm">
            {whenIndependent(fire)}
          </p>
        </div>
        {fire.progress !== undefined && (
          <div className="space-y-1">
            <Meter label="Progress to independence" value={fire.progress} />
            <p className="text-muted-foreground text-xs tabular-nums">
              {roundEuro(fire.portfolio)} of {roundEuro(fire.fire_number)} (
              {percent(fire.progress)})
            </p>
          </div>
        )}
        <dl className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-1.5 text-[13px]">
          <Figure
            label="Portfolio needed"
            note={`at ${percent(fire.withdrawal_rate, 2)} a year`}
            value={roundEuro(fire.fire_number)}
          />
          <Figure
            label="Portfolio needed with tax"
            note="if everything withdrawn is taxed"
            value={roundEuro(fire.fire_number_with_tax)}
          />
          <Figure
            label="Yearly expenses"
            value={roundEuro(fire.yearly_expenses)}
          />
          <Figure
            label="Saved per month"
            note={`${percent(fire.real_return, 2)} return after inflation assumed`}
            value={roundEuro(fire.monthly_saving)}
          />
        </dl>
        {fire.missing_settings.length > 0 && (
          <Status className="text-[13px]" state="info">
            Some figures need more settings:{" "}
            {fire.missing_settings.join(", ").replaceAll("_", " ")}.{" "}
            <Link className="underline underline-offset-4" href="/settings">
              Settings
            </Link>
          </Status>
        )}
      </div>
    </Panel>
  );
}

function Figure({
  label,
  note,
  value,
}: {
  label: string;
  note?: string;
  value: string;
}) {
  return (
    <>
      <dt>
        {label}
        {note && (
          <span className="block text-muted-foreground text-xs">{note}</span>
        )}
      </dt>
      <dd className="text-right font-medium tabular-nums">{value}</dd>
    </>
  );
}

/** What would be enough today to retire at an age without saving any more. */
export function Coast({ fire }: { fire: FireView }) {
  if (fire.coast.length === 0) {
    return null;
  }
  return (
    <Panel
      description={`Enough today to have ${roundEuro(fire.coast_target)} later without saving any more`}
      title="If I stopped saving"
    >
      <table className="w-full text-[13px]">
        <thead className="text-muted-foreground text-xs">
          <tr>
            <th className="pb-1 text-left font-medium" scope="col">
              Retire at
            </th>
            <th className="pb-1 text-right font-medium" scope="col">
              Needed today
            </th>
            <th className="w-[45%] pb-1 pl-5 text-left font-medium" scope="col">
              I have
            </th>
          </tr>
        </thead>
        <tbody>
          {fire.coast.map((coast) => (
            <tr key={coast.age}>
              <td className="py-1">{coast.age}</td>
              <td className="py-1 text-right font-medium tabular-nums">
                {roundEuro(coast.needed_today)}
              </td>
              <td className="py-1 pl-5">
                <span className="flex items-center gap-2">
                  <Meter
                    label={`Retire at ${coast.age}: reached`}
                    state={coast.progress >= 1 ? "good" : "normal"}
                    value={coast.progress}
                  />
                  <span className="w-10 shrink-0 text-right tabular-nums">
                    {percent(coast.progress, 0)}
                  </span>
                </span>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </Panel>
  );
}

/** The portfolio in the years to come, as planned. */
export function Projection({ fire }: { fire: FireView }) {
  if (fire.projection.length === 0) {
    return null;
  }
  const head = "pb-1 pl-3 text-right font-medium";
  const cell = "py-1 pl-3 text-right tabular-nums";
  return (
    <Panel
      description={`As planned, with ${percent(fire.real_return, 2)} return after inflation, in today's money`}
      title="The years ahead"
    >
      <table className="w-full text-[13px]">
        <thead className="align-bottom text-muted-foreground text-xs">
          <tr>
            <th className="pb-1 text-left font-medium" scope="col">
              In
            </th>
            <th className={head} scope="col">
              Portfolio
            </th>
            <th className={head} scope="col">
              Pays per year
            </th>
            <th
              className={head}
              scope="col"
              title="If everything left in the budget were saved, too"
            >
              If the rest is saved, too
            </th>
          </tr>
        </thead>
        <tbody>
          {fire.projection.map((point) => (
            <tr className="border-t" key={point.years}>
              <td className="whitespace-nowrap py-1">
                {point.years === 1 ? "1 year" : `${point.years} years`}{" "}
                <span className="text-muted-foreground">({point.year})</span>
              </td>
              <td className={cn(cell, "font-medium")}>
                {roundEuro(point.portfolio)}
              </td>
              <td className={cell}>{roundEuro(point.yearly_withdrawal)}</td>
              <td className={cn(cell, "text-muted-foreground")}>
                {roundEuro(point.portfolio_if_rest_saved)}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </Panel>
  );
}
