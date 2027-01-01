"use client";

import { useState } from "react";
import DeleteButton from "@/components/shared/delete-button";
import {
  AmountField,
  ChoiceField,
  DateField,
  NumberField,
  TextField,
} from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import { changes } from "@/lib/changes";
import { METRICS } from "@/lib/labels";
import { callTool } from "@/lib/tools";
import { type Goal, GoalKind, Metric } from "@/models/typeshare_definitions";

const KINDS = [
  { label: "Step", value: GoalKind.Step },
  { label: "Goal for this year", value: GoalKind.Yearly },
  { label: "Milestone", value: GoalKind.Milestone },
];

interface GoalDialogProps {
  goal: Partial<Goal>;
  /** Leave out to create a goal */
  id?: number;
  onClose: () => void;
}

export default function GoalDialog({ goal, id, onClose }: GoalDialogProps) {
  const [draft, setDraft] = useState(goal);
  const isNew = id === undefined;
  const set = (change: Partial<Goal>) =>
    setDraft((previous) => ({ ...previous, ...change }));
  const needsTarget =
    draft.metric !== undefined || draft.kind === GoalKind.Milestone;
  const Target =
    draft.metric === Metric.EmergencyFundMonths ? NumberField : AmountField;

  return (
    <FormDialog
      extra={
        !isNew && (
          <DeleteButton
            consequence="If you reached it, tick it off instead, and it stays in the list."
            id={id}
            kind="goal"
            name={`“${goal.text}”`}
            onDeleted={onClose}
          />
        )
      }
      onClose={onClose}
      onSubmit={() =>
        callTool("set_goal", isNew ? draft : { ...changes(goal, draft), id })
      }
      submit={isNew ? "Add" : "Save"}
      title={isNew ? "Add a goal" : "Edit goal"}
    >
      <TextField
        label="Goal"
        onChange={(text) => set({ text })}
        required
        value={draft.text}
      />
      <div className="grid gap-4 sm:grid-cols-2">
        <ChoiceField
          label="Kind"
          onChange={(kind) => set({ kind })}
          options={KINDS}
          value={draft.kind}
        />
        <NumberField
          hint="Place in its list"
          label="Position"
          min={1}
          onChange={(position) => set({ position })}
          value={draft.position}
        />
        <ChoiceField
          hint="Decides by itself when the goal is reached"
          label="Measured by"
          none="I tick it off myself"
          onChange={(metric) => set({ metric })}
          options={METRICS}
          value={draft.metric}
        />
        <Target
          key={String(draft.metric === Metric.EmergencyFundMonths)}
          label={
            draft.metric === Metric.EmergencyFundMonths
              ? "Target in months"
              : "Target"
          }
          min={0}
          onChange={(target) => set({ target })}
          required={needsTarget}
          value={draft.target}
        />
        <DateField
          label="Until"
          onChange={(due_date) => set({ due_date })}
          value={draft.due_date}
        />
        <DateField
          hint="Ticks it off"
          label="Reached on"
          onChange={(reached_at) => set({ reached_at })}
          value={draft.reached_at}
        />
      </div>
      <TextField
        label="Note"
        multiline
        onChange={(note) => set({ note })}
        value={draft.note}
      />
    </FormDialog>
  );
}
