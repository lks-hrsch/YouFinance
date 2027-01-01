import LineChart from "@/components/shared/line-chart";
import { Empty } from "@/components/shared/states";
import { shortMonth } from "@/lib/format";
import type { WealthPoint } from "@/models/typeshare_definitions";

interface HistoryChartProps {
  height?: number;
  history: WealthPoint[];
  /** Only net worth, for a small chart */
  simple?: boolean;
}

/** Net worth at the end of every month. */
export default function HistoryChart({
  height,
  history,
  simple = false,
}: HistoryChartProps) {
  if (history.length < 2) {
    return (
      <Empty>
        The line starts with the second month: record the balances of your
        accounts once a month.
      </Empty>
    );
  }
  const incomplete = history.filter((point) => point.incomplete);
  const netWorth = {
    area: true,
    color: "var(--chart-1)",
    label: "Net worth",
    values: history.map((point) => point.net_worth),
  };
  return (
    <>
      <LineChart
        height={height}
        lines={
          simple
            ? [netWorth]
            : [
                netWorth,
                {
                  color: "var(--chart-2)",
                  label: "Portfolio",
                  values: history.map((point) => point.portfolio),
                },
                {
                  color: "var(--chart-3)",
                  label: "Debts",
                  values: history.map((point) => point.debts),
                },
              ]
        }
        months={history.map((point) => point.month)}
        title="Net worth over time"
      />
      {incomplete.length > 0 && (
        <p className="mt-1 text-muted-foreground text-xs">
          Until {shortMonth(incomplete.at(-1).month)}, some accounts had no
          balance yet.
        </p>
      )}
    </>
  );
}
