import Amount from "@/components/shared/amount";
import { Empty } from "@/components/shared/states";
import { date } from "@/lib/format";
import type { Evaluation } from "@/models/typeshare_definitions";

export default function Evaluations({
  evaluations,
}: {
  evaluations: Evaluation[];
}) {
  if (evaluations.length === 0) {
    return (
      <Empty>
        None yet. Your agent can save a result here, e.g. whether a loan paid
        off.
      </Empty>
    );
  }
  return (
    <ul className="divide-y text-[13px]">
      {evaluations.map((evaluation) => (
        <li className="py-2 first:pt-0 last:pb-0" key={evaluation.key}>
          <details className="group">
            <summary className="cursor-pointer rounded-sm outline-none focus-visible:ring-2 focus-visible:ring-ring">
              <span className="font-medium">{evaluation.title}</span>
              {evaluation.status && (
                <span className="block pl-4">{evaluation.status}</span>
              )}
            </summary>
            <div className="mt-2 space-y-2 pl-4">
              <dl className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-1">
                {evaluation.figures.map((figure) => (
                  <div className="contents" key={figure.label}>
                    <dt className="text-muted-foreground">{figure.label}</dt>
                    <dd className="text-right tabular-nums">
                      {figure.text ?? <Amount value={figure.amount} />}
                    </dd>
                  </div>
                ))}
              </dl>
              {evaluation.note && <p>{evaluation.note}</p>}
              <p className="text-muted-foreground text-xs">
                As of {date(evaluation.as_of)}
                {evaluation.period_from &&
                  `, for ${date(evaluation.period_from)} to ${date(evaluation.period_to)}`}
              </p>
            </div>
          </details>
        </li>
      ))}
    </ul>
  );
}
