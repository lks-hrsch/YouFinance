"use client";

import { useState } from "react";
import DeleteButton from "@/components/shared/delete-button";
import ErrorDialog from "@/components/shared/error-dialog";
import {
  AmountField,
  ChoiceField,
  TextField,
} from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import { changes } from "@/lib/changes";
import { callTool, sameName, useOnce } from "@/lib/tools";
import type { Pot } from "@/models/typeshare_definitions";

interface PotDialogProps {
  /** Leave out to create a pot */
  name?: string;
  onClose: () => void;
}

async function open(name?: string) {
  const [{ pots }, { accounts }] = await Promise.all([
    callTool("pots", {}),
    callTool("accounts", {}),
  ]);
  const entry = pots.find(({ pot }) => pot.name === name);
  return {
    accounts: accounts
      .filter((account) => !account.hidden)
      .map((account) => account.name),
    groups: [...new Set(pots.map(({ pot }) => pot.group).filter(Boolean))],
    id: entry?.id,
    pot: entry?.pot ?? { name: name ?? "" },
  };
}

/** Reads the stored pots first, because a transfer only knows the name. */
export default function PotDialog({ name, onClose }: PotDialogProps) {
  const { data, error } = useOnce(() => open(name));
  if (error) {
    return <ErrorDialog message={error} onClose={onClose} title="Pot" />;
  }
  return data && <PotForm {...data} onClose={onClose} />;
}

/** The tool would change a pot that has this name already. */
async function add(pot: Pot) {
  const { pots } = await callTool("pots", {});
  const same = pots.find((entry) => sameName(entry.pot.name, pot.name));
  if (same) {
    throw new Error(
      `There is already a pot named “${same.pot.name}”. Choose it in the list to change it.`
    );
  }
  await callTool("set_pot", pot);
}

interface PotFormProps {
  accounts: string[];
  groups: string[];
  id?: number;
  onClose: () => void;
  pot: Pot;
}

function PotForm({ accounts, groups, id, onClose, pot }: PotFormProps) {
  const [draft, setDraft] = useState(pot);
  const set = (change: Partial<Pot>) =>
    setDraft((previous) => ({ ...previous, ...change }));
  return (
    <FormDialog
      extra={
        id !== undefined && (
          <DeleteButton
            consequence="Its budget items stay, but without a pot: their money then stays on the main account."
            id={id}
            kind="pot"
            name={pot.name}
            onDeleted={onClose}
          />
        )
      }
      onClose={onClose}
      onSubmit={() =>
        id === undefined
          ? add(draft)
          : callTool("set_pot", { ...changes(pot, draft), id })
      }
      submit={id === undefined && !pot.name ? "Add" : "Save"}
      title={pot.name ? `Pot: ${pot.name}` : "Add a pot"}
    >
      <TextField
        label="Name"
        onChange={(name) => set({ name })}
        required
        value={draft.name}
      />
      <TextField
        hint="Pots of one group get a common transfer"
        label="Group"
        onChange={(group) => set({ group })}
        suggestions={groups}
        value={draft.group}
      />
      <ChoiceField
        hint="Where the money of this pot is"
        label="Account"
        none="No account of its own"
        onChange={(account) => set({ account })}
        options={accounts.map((account) => ({
          label: account,
          value: account,
        }))}
        value={draft.account}
      />
      <AmountField
        hint="Stop filling the pot at this balance"
        label="Cap"
        min={0}
        onChange={(cap) => set({ cap })}
        value={draft.cap}
      />
      <TextField
        label="Note"
        onChange={(note) => set({ note })}
        value={draft.note}
      />
    </FormDialog>
  );
}
