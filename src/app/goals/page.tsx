"use client";

import Link from "next/link";
import { Coast, Fire, Projection } from "@/components/goals/fire";
import GoalList from "@/components/goals/goal-list";
import WhatIf from "@/components/goals/what-if";
import Panel from "@/components/shared/panel";
import { Empty, Loaded } from "@/components/shared/states";
import { useTool } from "@/lib/tools";
import { GoalKind } from "@/models/typeshare_definitions";

export default function GoalsPage() {
  const goals = useTool("goals", {});
  return (
    <>
      <h1 className="mb-4 font-semibold text-2xl tracking-tight">Goals</h1>
      <div className="grid gap-4">
        <Loaded state={goals}>
          {(data) => (
            <div className="grid items-start gap-4 lg:grid-cols-2">
              <div className="grid min-w-0 gap-4">
                <GoalList
                  description="One after the other"
                  empty="What comes first, what comes next? Add the first step."
                  goals={data.steps}
                  kind={GoalKind.Step}
                  title="Steps"
                />
                <Panel title="My rules">
                  {data.rules.length === 0 ? (
                    <Empty>
                      Write down your own rules in the{" "}
                      <Link
                        className="underline underline-offset-4"
                        href="/settings"
                      >
                        settings
                      </Link>
                      .
                    </Empty>
                  ) : (
                    <ul className="list-disc space-y-1 pl-5 text-sm">
                      {data.rules.map((rule) => (
                        <li key={rule}>{rule}</li>
                      ))}
                    </ul>
                  )}
                </Panel>
              </div>
              <div className="grid min-w-0 gap-4">
                <GoalList
                  description="With what is needed per month"
                  empty="No goals for this year yet."
                  goals={data.yearly}
                  kind={GoalKind.Yearly}
                  title="This year"
                />
              </div>
              <div className="min-w-0 lg:col-span-2">
                <GoalList
                  description="Amounts to reach"
                  empty="Add an amount, e.g. the first 10,000 €."
                  goals={data.milestones}
                  kind={GoalKind.Milestone}
                  title="Milestones"
                  wide
                />
              </div>
            </div>
          )}
        </Loaded>
        <WhatIf />
        <Loaded state={goals}>
          {(data) => (
            <div className="grid items-start gap-4 lg:grid-cols-2">
              <div className="grid min-w-0 gap-4">
                <Fire fire={data.fire} />
                <Coast fire={data.fire} />
              </div>
              <Projection fire={data.fire} />
            </div>
          )}
        </Loaded>
      </div>
    </>
  );
}
