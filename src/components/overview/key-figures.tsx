import { TriangleAlert } from "lucide-react";
import Meter from "@/components/shared/meter";
import Tile, { Tiles } from "@/components/shared/tile";
import { euro, months, percent, roundEuro } from "@/lib/format";
import type { OverviewView } from "@/models/typeshare_definitions";

export default function KeyFigures({ overview }: { overview: OverviewView }) {
  const { emergency_fund: fund, totals } = overview;
  const tooMuch = totals.left < 0;
  return (
    <Tiles>
      <Tile
        href="/budget"
        label="Left this month"
        value={
          <span
            className={
              tooMuch
                ? "inline-flex items-center gap-1.5 text-critical-text"
                : undefined
            }
          >
            {tooMuch && <TriangleAlert aria-hidden className="size-5" />}
            {euro(totals.left)}
          </span>
        }
      >
        {tooMuch
          ? "More is planned than comes in"
          : `of ${euro(totals.income)} income`}
      </Tile>
      <Tile
        href="/budget"
        label="Saving rate"
        value={percent(totals.saving_rate)}
      >
        <Against
          label="Saving rate compared with its target"
          missing="No target set"
          reached={totals.saving_rate >= totals.saving_rate_target}
          share={totals.saving_rate / totals.saving_rate_target}
          target={
            totals.saving_rate_target && percent(totals.saving_rate_target)
          }
        />
      </Tile>
      <Tile
        href="/wealth"
        label="Net worth"
        value={roundEuro(overview.net_worth)}
      >
        {roundEuro(overview.liquid)} of it available
      </Tile>
      <Tile
        href="/portfolio"
        label="Portfolio"
        value={roundEuro(overview.portfolio)}
      >
        Depots and crypto
      </Tile>
      <Tile href="/wealth" label="Emergency fund" value={months(fund.months)}>
        <Against
          label="Emergency fund compared with its target"
          missing={euro(fund.amount)}
          reached={fund.months >= fund.target_months}
          share={fund.months / fund.target_months}
          target={fund.target_months && months(fund.target_months)}
        />
      </Tile>
      <Tile href="/wealth" label="Debts" value={roundEuro(overview.debts)}>
        {overview.debts > 0 ? "Loans still to pay back" : "Nothing to pay back"}
      </Tile>
    </Tiles>
  );
}

function Against({
  label,
  missing,
  reached,
  share,
  target,
}: {
  label: string;
  missing: string;
  reached: boolean;
  share: number;
  target?: number | string;
}) {
  if (!target) {
    return missing;
  }
  return (
    <div className="space-y-1.5">
      <p>{reached ? `Target of ${target} reached` : `Target ${target}`}</p>
      <Meter label={label} state={reached ? "good" : "normal"} value={share} />
    </div>
  );
}
