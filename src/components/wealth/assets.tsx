"use client";

import { Plus } from "lucide-react";
import { useState } from "react";
import Amount from "@/components/shared/amount";
import DeleteButton from "@/components/shared/delete-button";
import {
  AmountField,
  DateField,
  PercentField,
  TextField,
} from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import LinkButton from "@/components/shared/link-button";
import Panel from "@/components/shared/panel";
import { Empty } from "@/components/shared/states";
import Status from "@/components/shared/status";
import { Button } from "@/components/ui/button";
import { changes } from "@/lib/changes";
import { date, euro, percent, today } from "@/lib/format";
import { callTool } from "@/lib/tools";
import { cn } from "@/lib/utils";
import type {
  Asset,
  AssetView,
  Ratio,
  WealthView,
} from "@/models/typeshare_definitions";

/** Things that lose value, and the limits I set myself for them. */
export default function Assets({ wealth }: { wealth: WealthView }) {
  const [editing, setEditing] = useState<AssetView | "new">();
  const head = "px-2 py-2 font-medium text-muted-foreground text-xs";
  const cell = "border-t border-border/60 px-2 py-1.5 align-top";
  return (
    <Panel
      actions={
        <Button onClick={() => setEditing("new")} size="sm" variant="outline">
          <Plus aria-hidden />
          Add
        </Button>
      }
      description="Cars, tech, furniture at the value you entered"
      flush
      title="Things that lose value"
    >
      {wealth.asset_list.length === 0 ? (
        <div className="px-4 pb-3">
          <Empty>Nothing entered.</Empty>
        </div>
      ) : (
        <table className="w-full text-[13px]">
          <thead>
            <tr>
              <th className={cn(head, "pl-4 text-left")} scope="col">
                Name
              </th>
              <th className={cn(head, "text-right")} scope="col">
                Value
              </th>
              <th className={cn(head, "pr-4 text-right")} scope="col">
                Loses per year
              </th>
            </tr>
          </thead>
          <tbody>
            {wealth.asset_list.map((asset) => (
              <tr key={asset.id}>
                <td className={cn(cell, "pl-4")}>
                  <LinkButton onClick={() => setEditing(asset)}>
                    {asset.name}
                  </LinkButton>
                  <span className="block text-muted-foreground text-xs">
                    {asset.group}, as of {date(asset.as_of)}
                    {asset.note && ` · ${asset.note}`}
                  </span>
                </td>
                <td className={cn(cell, "text-right font-semibold")}>
                  <Amount value={asset.value} />
                </td>
                <td className={cn(cell, "pr-4 text-right")}>
                  <Amount value={asset.yearly_loss} />
                  <span className="block text-muted-foreground text-xs">
                    {percent(asset.yearly_loss_rate)}
                  </span>
                </td>
              </tr>
            ))}
            <tr className="font-semibold">
              <th className="border-t px-2 py-2 pl-4 text-left" scope="row">
                Total
              </th>
              <td className="border-t px-2 py-2 text-right">
                <Amount value={wealth.assets} />
              </td>
              <td className="border-t py-2 pr-4 text-right">
                <Amount value={wealth.yearly_loss} />
              </td>
            </tr>
          </tbody>
        </table>
      )}
      {wealth.ratios.length > 0 && <Limits ratios={wealth.ratios} />}
      {editing && (
        <AssetDialog
          asset={editing === "new" ? undefined : editing}
          groups={[...new Set(wealth.asset_list.map((asset) => asset.group))]}
          onClose={() => setEditing(undefined)}
        />
      )}
    </Panel>
  );
}

function Limits({ ratios }: { ratios: Ratio[] }) {
  return (
    <div className="border-t px-4 pt-3 pb-4 text-[13px]">
      <h3 className="mb-1.5 font-semibold">My limits</h3>
      <ul className="space-y-1.5">
        {ratios.map((ratio) => (
          <li
            className="grid grid-cols-[minmax(0,1fr)_auto] items-start gap-4"
            key={ratio.label}
          >
            <span>
              {ratio.label}
              <span className="block text-muted-foreground text-xs">
                {euro(ratio.amount)}
              </span>
            </span>
            <span className="text-right">
              <span className="font-medium tabular-nums">
                {percent(ratio.share)}
              </span>
              <span className="block text-xs">
                <LimitState ratio={ratio} />
              </span>
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

function LimitState({ ratio }: { ratio: Ratio }) {
  if (ratio.ok === undefined) {
    return <span className="text-muted-foreground">no limit set</span>;
  }
  return (
    <Status state={ratio.ok ? "good" : "warning"}>
      {ratio.ok ? "ok" : "too high"}, limit {percent(ratio.limit)}
    </Status>
  );
}

function AssetDialog({
  asset,
  groups,
  onClose,
}: {
  asset?: AssetView;
  groups: string[];
  onClose: () => void;
}) {
  const [before] = useState<Partial<Asset>>(() => {
    if (!asset) {
      return { as_of: today() };
    }
    const { id, yearly_loss, ...entered } = asset;
    return entered;
  });
  const [draft, setDraft] = useState(before);
  const [dated, setDated] = useState(false);
  const set = (change: Partial<Asset>) =>
    setDraft((previous) => ({ ...previous, ...change }));
  return (
    <FormDialog
      extra={
        asset && (
          <DeleteButton
            consequence="It disappears from net worth. To record a new value, change the value and its date instead."
            id={asset.id}
            kind="asset"
            name={asset.name}
            onDeleted={onClose}
          />
        )
      }
      onClose={onClose}
      onSubmit={() =>
        callTool(
          "set_asset",
          asset ? { ...changes(before, draft), id: asset.id } : draft
        )
      }
      submit={asset ? "Save" : "Add"}
      title={asset ? asset.name : "Add something that loses value"}
    >
      <div className="grid gap-4 sm:grid-cols-2">
        <TextField
          label="Name"
          onChange={(name) => set({ name })}
          required
          value={draft.name}
        />
        <TextField
          hint="“cars” has a limit of its own"
          label="Group"
          onChange={(group) => set({ group })}
          required
          suggestions={[...new Set([...groups, "cars", "tech", "furniture"])]}
          value={draft.group}
        />
        <AmountField
          label="Value"
          min={0}
          onChange={(value) =>
            set(dated ? { value } : { as_of: today(), value })
          }
          required
          value={draft.value}
        />
        <DateField
          label="As of"
          onChange={(as_of) => {
            setDated(true);
            set({ as_of });
          }}
          required
          value={draft.as_of}
        />
        <PercentField
          hint="e.g. 15 % for a car"
          label="Loses per year"
          onChange={(yearly_loss_rate) => set({ yearly_loss_rate })}
          value={draft.yearly_loss_rate}
        />
      </div>
      <TextField
        label="Note"
        onChange={(note) => set({ note })}
        value={draft.note}
      />
    </FormDialog>
  );
}
