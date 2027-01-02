"use client";

import { Plus } from "lucide-react";
import { useState } from "react";
import Amount from "@/components/shared/amount";
import LinkButton from "@/components/shared/link-button";
import Meter from "@/components/shared/meter";
import Panel from "@/components/shared/panel";
import { Empty } from "@/components/shared/states";
import { Button } from "@/components/ui/button";
import { date, euro, months, percent } from "@/lib/format";
import { cn } from "@/lib/utils";
import type {
  PotTransfer,
  TransferGroup,
  TransfersView,
} from "@/models/typeshare_definitions";
import PotDialog from "./pot-dialog";

/** undefined: closed, "": a new pot */
type Editing = string | undefined;

interface TransfersProps {
  transfers: TransfersView;
}

/** Items without a pot come as a group of their own, but nothing is transferred for them. */
function split(transfers: TransfersView) {
  const stays = (group: TransferGroup) =>
    group.pots.every((pot) => pot.pot === undefined);
  return {
    groups: transfers.groups.filter((group) => !stays(group)),
    staying: transfers.groups
      .filter(stays)
      .flatMap((group) => group.pots.flatMap((pot) => pot.items))
      .map((item) => item.label)
      .join(", "),
  };
}

/** What to move where on payday, next to the budget as in a spreadsheet. */
export function TransfersPanel({ transfers }: TransfersProps) {
  const [withCapital, setWithCapital] = useState(false);
  const [editing, setEditing] = useState<Editing>();
  const { groups, staying } = split(transfers);
  return (
    <Panel
      actions={
        <label className="flex items-center gap-1.5 text-muted-foreground text-xs">
          <input
            checked={withCapital}
            className="accent-primary"
            onChange={(event) => setWithCapital(event.target.checked)}
            type="checkbox"
          />
          Portfolio needed
        </label>
      }
      flush
      title="Transfers on payday"
    >
      {groups.length === 0 && (
        <div className="px-4 pb-3">
          <Empty>
            Give a budget item a pot, and its monthly share shows up here.
          </Empty>
        </div>
      )}
      <table className="w-full text-[13px]">
        {withCapital && (
          <thead className="text-muted-foreground text-xs">
            <tr>
              <th className="py-1 pl-4 text-left font-medium" scope="col">
                Pot
              </th>
              <th className="px-2 py-1 text-right font-medium" scope="col">
                Per month
              </th>
              <th
                className="px-2 py-1 text-right font-medium"
                scope="col"
                title={`Portfolio that pays this pot forever at ${percent(transfers.withdrawal_rate, 2)} per year`}
              >
                Needed at {percent(transfers.withdrawal_rate, 2)}
              </th>
              <th className="py-1 pr-4 pl-2 text-right font-medium" scope="col">
                Covered
              </th>
            </tr>
          </thead>
        )}
        {groups.map((group) => (
          <CompactGroup
            group={group}
            key={group.name}
            onEdit={setEditing}
            withCapital={withCapital}
          />
        ))}
        <tbody className="border-t">
          <tr className="font-semibold">
            <th className="py-2 pl-4 text-left" scope="row">
              All transfers
            </th>
            <td
              className={cn("py-2 text-right", withCapital ? "px-2" : "pr-4")}
            >
              <Amount value={transfers.total} />
            </td>
            {withCapital && <td colSpan={2} />}
          </tr>
          <tr className="text-muted-foreground">
            <th className="pb-3 pl-4 text-left font-normal" scope="row">
              Stays on the main account
              {!withCapital && (
                <span className="block pr-2 text-xs">{staying}</span>
              )}
            </th>
            <td
              className={cn(
                "pb-3 text-right align-top",
                withCapital ? "px-2" : "pr-4"
              )}
            >
              <Amount value={transfers.stays_on_main_account} />
            </td>
            {withCapital && <td colSpan={2} />}
          </tr>
        </tbody>
      </table>
      {editing !== undefined && (
        <PotDialog name={editing} onClose={() => setEditing(undefined)} />
      )}
    </Panel>
  );
}

interface GroupProps {
  group: TransferGroup;
  onEdit: (pot: string) => void;
}

/** A pot without a group is its own group, one line is enough then. */
function isSingle(group: TransferGroup) {
  return group.pots.length === 1 && group.pots[0].pot === group.name;
}

function CompactGroup({
  group,
  onEdit,
  withCapital,
}: GroupProps & { withCapital: boolean }) {
  const single = isSingle(group);
  return (
    <tbody className="border-t">
      {!single && (
        <tr className="bg-muted/70 font-semibold">
          <th className="py-1.5 pl-4 text-left" scope="rowgroup">
            {group.name}
          </th>
          <td
            className={cn("py-1.5 text-right", withCapital ? "px-2" : "pr-4")}
          >
            <Amount value={group.total} />
          </td>
          {withCapital && <td colSpan={2} />}
        </tr>
      )}
      {group.pots.map((pot) => (
        <tr key={pot.pot}>
          <td className="py-1.5 pl-4 align-top">
            <PotName bold={single} onEdit={onEdit} pot={pot} />
            {!withCapital && <PotDetails pot={pot} />}
          </td>
          <td
            className={cn(
              "py-1.5 text-right align-top",
              withCapital ? "px-2" : "pr-4",
              single ? "font-semibold" : "font-medium"
            )}
          >
            <Amount value={pot.monthly} />
          </td>
          {withCapital && (
            <>
              <td className="px-2 py-1.5 text-right align-top text-muted-foreground">
                <Amount rounded value={pot.capital_needed} />
              </td>
              <td className="py-1.5 pr-4 pl-2 text-right align-top text-muted-foreground tabular-nums">
                {percent(pot.covered_by_portfolio, 0)}
              </td>
            </>
          )}
        </tr>
      ))}
    </tbody>
  );
}

function PotName({
  bold,
  onEdit,
  pot,
}: {
  bold: boolean;
  onEdit: (pot: string) => void;
  pot: PotTransfer;
}) {
  return (
    <LinkButton
      className={cn(bold && "font-semibold")}
      onClick={() => onEdit(pot.pot)}
      title="Edit this pot"
    >
      {pot.pot}
    </LinkButton>
  );
}

/** Why less is transferred than the items cost. */
function ArrivesDirectly({ pot }: { pot: PotTransfer }) {
  return (
    pot.arrives_directly > 0 && (
      <p className="tabular-nums">
        {euro(pot.arrives_directly)} arrives there directly
      </p>
    )
  );
}

function PotDetails({ pot }: { pot: PotTransfer }) {
  const items = pot.items.map((item) => item.label).join(", ");
  return (
    <div className="space-y-1 pr-2 text-muted-foreground text-xs">
      {items && items !== pot.pot && <p>{items}</p>}
      <ArrivesDirectly pot={pot} />
      {pot.cap !== undefined && pot.filled !== undefined && (
        <div className="max-w-60 space-y-1 pt-0.5">
          <Meter label={`${pot.pot}: filled`} value={pot.filled} />
          <p className="tabular-nums">
            {euro(pot.balance)} of {euro(pot.cap)}
            {pot.months_until_full > 0 &&
              `, full in ${months(pot.months_until_full)}`}
            {pot.filled >= 1 && ", full"}
          </p>
        </div>
      )}
    </div>
  );
}

/** All that is known about the pots, one row each. */
export function PotsPanel({ transfers }: TransfersProps) {
  const [editing, setEditing] = useState<Editing>();
  const { groups, staying } = split(transfers);
  const head = "px-2 py-2 font-medium text-muted-foreground text-xs";
  return (
    <Panel
      actions={
        <Button onClick={() => setEditing("")} size="sm" variant="outline">
          <Plus aria-hidden />
          Add pot
        </Button>
      }
      description="Filled on payday from the main account"
      flush
      title="Pots"
    >
      <div className="overflow-x-auto">
        <table className="w-full min-w-[56rem] text-[13px]">
          <thead>
            <tr>
              <th className={cn(head, "pl-4 text-left")} scope="col">
                Pot
              </th>
              <th className={cn(head, "text-right")} scope="col">
                Per month
              </th>
              <th className={cn(head, "pl-6 text-left")} scope="col">
                For
              </th>
              <th className={cn(head, "text-left")} scope="col">
                Account
              </th>
              <th className={cn(head, "text-right")} scope="col">
                Balance
              </th>
              <th className={cn(head, "w-40 pl-6 text-left")} scope="col">
                Up to the cap
              </th>
              <th className={cn(head, "text-right")} scope="col">
                Portfolio needed at {percent(transfers.withdrawal_rate, 2)}
              </th>
              <th className={cn(head, "pr-4 text-right")} scope="col">
                Covered
              </th>
            </tr>
          </thead>
          {groups.map((group) => (
            <WideGroup group={group} key={group.name} onEdit={setEditing} />
          ))}
          <tbody className="border-t">
            <tr className="font-semibold">
              <th className="py-2 pl-4 text-left" scope="row">
                All transfers
              </th>
              <td className="px-2 py-2 text-right">
                <Amount value={transfers.total} />
              </td>
              <td colSpan={6} />
            </tr>
            <tr className="text-muted-foreground">
              <th className="pb-3 pl-4 text-left font-normal" scope="row">
                Stays on the main account
              </th>
              <td className="px-2 pb-3 text-right align-top">
                <Amount value={transfers.stays_on_main_account} />
              </td>
              <td className="pr-4 pb-3 pl-6" colSpan={6}>
                {staying}
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      {editing !== undefined && (
        <PotDialog name={editing} onClose={() => setEditing(undefined)} />
      )}
    </Panel>
  );
}

function WideGroup({ group, onEdit }: GroupProps) {
  const single = isSingle(group);
  const cell = "px-2 py-1.5 align-top";
  return (
    <tbody className="border-t">
      {!single && (
        <tr className="bg-muted/70 font-semibold">
          <th className={cn(cell, "pl-4 text-left")} scope="rowgroup">
            {group.name}
          </th>
          <td className={cn(cell, "text-right")}>
            <Amount value={group.total} />
          </td>
          <td colSpan={6} />
        </tr>
      )}
      {group.pots.map((pot) => (
        <tr key={pot.pot}>
          <td className={cn(cell, "pl-4")}>
            <PotName bold={single} onEdit={onEdit} pot={pot} />
            <div className="text-muted-foreground text-xs">
              <ArrivesDirectly pot={pot} />
              {pot.note && <p>{pot.note}</p>}
            </div>
          </td>
          <td className={cn(cell, "text-right font-semibold")}>
            <Amount value={pot.monthly} />
          </td>
          <td className={cn(cell, "max-w-72 pl-6 text-muted-foreground")}>
            {pot.items.map((item) => item.label).join(", ")}
          </td>
          <td className={cn(cell, "text-muted-foreground")}>{pot.account}</td>
          <td
            className={cn(cell, "text-right")}
            title={pot.balance_date && `As of ${date(pot.balance_date)}`}
          >
            <Amount value={pot.balance} />
          </td>
          <td className={cn(cell, "pl-6")}>
            {pot.cap === undefined ? (
              <span className="text-muted-foreground">No cap</span>
            ) : (
              <CapMeter pot={pot} />
            )}
          </td>
          <td className={cn(cell, "text-right text-muted-foreground")}>
            <Amount rounded value={pot.capital_needed} />
          </td>
          <td
            className={cn(
              cell,
              "pr-4 text-right text-muted-foreground tabular-nums"
            )}
          >
            {percent(pot.covered_by_portfolio, 0)}
          </td>
        </tr>
      ))}
    </tbody>
  );
}

function CapMeter({ pot }: { pot: PotTransfer }) {
  if (pot.filled === undefined) {
    return (
      <span className="text-muted-foreground">
        {euro(pot.cap)}, balance unknown
      </span>
    );
  }
  return (
    <div className="space-y-1 pt-1.5">
      <Meter label={`${pot.pot}: filled`} value={pot.filled} />
      <p className="text-muted-foreground text-xs tabular-nums">
        {percent(pot.filled, 0)} of {euro(pot.cap)}
        {pot.months_until_full > 0 && `, ${months(pot.months_until_full)} left`}
      </p>
    </div>
  );
}
