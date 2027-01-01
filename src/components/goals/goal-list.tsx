"use client";

import { Check, Plus } from "lucide-react";
import { useState } from "react";
import LinkButton from "@/components/shared/link-button";
import Panel from "@/components/shared/panel";
import { Empty, ErrorNote } from "@/components/shared/states";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { date, today } from "@/lib/format";
import { callTool, errorText } from "@/lib/tools";
import { cn } from "@/lib/utils";
import {
  type Goal,
  GoalKind,
  type GoalView,
} from "@/models/typeshare_definitions";
import GoalDialog from "./goal-dialog";
import GoalProgress from "./progress";

interface GoalListProps {
  description: string;
  empty: string;
  goals: GoalView[];
  kind: GoalKind;
  title: string;
  /** The list fills the page, so it takes two columns. */
  wide?: boolean;
}

/** Steps, yearly goals or milestones. The first open one is the next. */
export default function GoalList({
  description,
  empty,
  goals,
  kind,
  title,
  wide,
}: GoalListProps) {
  const [editing, setEditing] = useState<{
    goal: Partial<Goal>;
    id?: number;
  }>();
  const [error, setError] = useState<string>();
  // goals of a year have no order
  const next =
    kind === GoalKind.Yearly ? undefined : goals.find((view) => !view.reached);
  const last = Math.max(0, ...goals.map((view) => view.goal.position ?? 0));

  const toggle = async (view: GoalView) => {
    setError(undefined);
    try {
      await callTool("set_goal", {
        id: view.id,
        reached_at: view.goal.reached_at ? null : today(),
      });
    } catch (failure) {
      setError(errorText(failure));
    }
  };

  return (
    <Panel
      actions={
        <Button
          aria-label={`Add to ${title}`}
          onClick={() => setEditing({ goal: { kind, position: last + 1 } })}
          size="sm"
          variant="outline"
        >
          <Plus aria-hidden />
          Add
        </Button>
      }
      description={description}
      title={title}
    >
      {error && <ErrorNote message={error} />}
      {goals.length === 0 && <Empty>{empty}</Empty>}
      <ol className={cn(wide && "gap-x-8 lg:columns-2")}>
        {goals.map((view, index) => (
          <li
            className="flex break-inside-avoid gap-3 border-t py-2.5 first:border-t-0 first:pt-1 last:pb-0"
            key={view.id}
          >
            <Mark
              isNext={view === next}
              number={kind === GoalKind.Step ? index + 1 : undefined}
              onToggle={() => toggle(view)}
              view={view}
            />
            <div className="min-w-0 flex-1 space-y-1.5">
              <p className="flex flex-wrap items-center gap-x-2">
                <LinkButton
                  className={cn(
                    "text-sm",
                    view === next && "font-semibold",
                    view.reached && "text-muted-foreground"
                  )}
                  onClick={() => setEditing(view)}
                >
                  {view.goal.text}
                </LinkButton>
                {view === next && <Badge variant="secondary">Next</Badge>}
                {view.reached && (
                  <span className="text-muted-foreground text-xs">
                    {view.goal.reached_at
                      ? `done ${date(view.goal.reached_at)}`
                      : "reached"}
                  </span>
                )}
                {!view.reached && view.goal.due_date && (
                  <span className="text-muted-foreground text-xs">
                    until {date(view.goal.due_date)}
                  </span>
                )}
              </p>
              {view.goal.note && (
                <p className="text-muted-foreground text-xs">
                  {view.goal.note}
                </p>
              )}
              <GoalProgress view={view} />
            </div>
          </li>
        ))}
      </ol>
      {editing && (
        <GoalDialog {...editing} onClose={() => setEditing(undefined)} />
      )}
    </Panel>
  );
}

/** The circle in front of a goal: ticks it off, or takes the tick back. */
function Mark({
  isNext,
  number,
  onToggle,
  view,
}: {
  isNext: boolean;
  number?: number;
  onToggle: () => void;
  view: GoalView;
}) {
  const ticked = view.goal.reached_at !== undefined;
  // reached by its figure alone: there is no tick to take back
  const fixed = view.reached && !ticked;
  return (
    <button
      aria-label={`${view.goal.text}: done`}
      aria-pressed={view.reached}
      className={cn(
        "group mt-px flex size-6 shrink-0 items-center justify-center rounded-full border font-medium text-xs tabular-nums outline-none focus-visible:ring-2 focus-visible:ring-ring",
        view.reached
          ? "border-good bg-good text-white"
          : "border-chart-rest text-muted-foreground hover:border-good",
        isNext && "border-foreground text-foreground"
      )}
      disabled={fixed}
      onClick={onToggle}
      title={ticked ? "Take the tick back" : "Tick off"}
      type="button"
    >
      {view.reached ? (
        <Check aria-hidden className="size-3.5" />
      ) : (
        <>
          <span className="group-hover:hidden">{number}</span>
          <Check aria-hidden className="hidden size-3.5 group-hover:block" />
        </>
      )}
    </button>
  );
}
