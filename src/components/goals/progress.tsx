import Meter from "@/components/shared/meter";
import { euro, months, percent } from "@/lib/format";
import { type GoalView, Metric } from "@/models/typeshare_definitions";

/** A goal counts euros, or months for the emergency fund. */
function figure(view: GoalView, value?: number) {
  return view.goal.metric === Metric.EmergencyFundMonths
    ? months(value)
    : euro(value);
}

/** How far a goal with a figure is, and what it takes per month to be in time. */
export default function GoalProgress({ view }: { view: GoalView }) {
  const { current, goal, monthly_needed, progress, reached } = view;
  if (goal.target === undefined || reached) {
    return null;
  }
  const isDebt = goal.metric === Metric.Debts;
  return (
    <div className="space-y-1 text-muted-foreground text-xs">
      {progress !== undefined && (
        <Meter
          className="max-w-md"
          label={`${goal.text}: progress`}
          value={progress}
        />
      )}
      <p className="tabular-nums">
        {figure(view, current)} {isDebt ? "left, target" : "of"}{" "}
        {figure(view, goal.target)}
        {progress !== undefined && ` (${percent(progress, 0)})`}
      </p>
      {monthly_needed !== undefined && (
        <p>
          <span className="font-medium text-foreground tabular-nums">
            {euro(monthly_needed)}
          </span>{" "}
          per month needed to be in time
        </p>
      )}
    </div>
  );
}
