"use client";

import { Pencil, Plus, ShieldCheck, Users } from "lucide-react";
import { useState } from "react";
import Amount from "@/components/shared/amount";
import LinkButton from "@/components/shared/link-button";
import Panel from "@/components/shared/panel";
import { Empty } from "@/components/shared/states";
import Status from "@/components/shared/status";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { date, percent } from "@/lib/format";
import { ACCOUNT_KIND } from "@/lib/labels";
import { useTool } from "@/lib/tools";
import { cn } from "@/lib/utils";
import {
  AccountKind,
  type AccountView,
  type WealthView,
} from "@/models/typeshare_definitions";
import AccountDialog from "./account-dialog";
import BalanceDialog from "./balance-dialog";

type Open =
  | { account?: AccountView; what: "account" }
  | { account: AccountView; what: "balance" };

/** All accounts by kind, with the balance one click away. */
export default function Accounts({ wealth }: { wealth: WealthView }) {
  const all = useTool("accounts", {});
  const [open, setOpen] = useState<Open>();
  const hidden = all.data?.accounts.filter((account) => account.hidden) ?? [];
  const closed = wealth.accounts.filter((account) => account.closed);
  const groups = Object.values(AccountKind)
    .map((kind) => ({
      accounts: wealth.accounts.filter(
        (account) => account.kind === kind && !account.closed
      ),
      kind,
    }))
    .filter(({ accounts }) => accounts.length > 0);

  return (
    <Panel
      actions={
        <Button
          onClick={() => setOpen({ what: "account" })}
          size="sm"
          variant="outline"
        >
          <Plus aria-hidden />
          Add account
        </Button>
      }
      description="Choose a balance to update it"
      flush
      title="Accounts"
    >
      {wealth.accounts.length === 0 && (
        <div className="px-4 pb-3">
          <Empty>No accounts yet.</Empty>
        </div>
      )}
      <table className="w-full text-[13px]">
        {groups.map(({ accounts, kind }) => (
          <tbody className="border-t" key={kind}>
            <tr className="bg-muted/70">
              <th
                className="px-4 py-1.5 text-left font-semibold"
                colSpan={3}
                scope="rowgroup"
              >
                {ACCOUNT_KIND[kind]}
              </th>
            </tr>
            {accounts.map((account) => (
              <AccountRow
                account={account}
                key={account.id}
                onOpen={setOpen}
                outdated={wealth.outdated.some(
                  (balance) => balance.account_id === account.id
                )}
              />
            ))}
          </tbody>
        ))}
      </table>
      <Aside
        accounts={closed}
        label="Empty since"
        onOpen={setOpen}
        text={(account) => `${account.name} (${date(account.balance_date)})`}
      />
      <Aside
        accounts={hidden}
        label="Hidden"
        onOpen={setOpen}
        text={(account) => account.name}
      />
      {open?.what === "account" && (
        <AccountDialog
          account={open.account}
          onClose={() => setOpen(undefined)}
        />
      )}
      {open?.what === "balance" && (
        <BalanceDialog
          account={open.account}
          onClose={() => setOpen(undefined)}
        />
      )}
    </Panel>
  );
}

/** Accounts that are only named, in one line. */
function Aside({
  accounts,
  label,
  onOpen,
  text,
}: {
  accounts: AccountView[];
  label: string;
  onOpen: (open: Open) => void;
  text: (account: AccountView) => string;
}) {
  if (accounts.length === 0) {
    return null;
  }
  return (
    <p className="border-t px-4 py-2 text-muted-foreground text-xs">
      {label}:{" "}
      {accounts.map((account, index) => (
        <span key={account.id}>
          {index > 0 && ", "}
          <LinkButton onClick={() => onOpen({ account, what: "account" })}>
            {text(account)}
          </LinkButton>
        </span>
      ))}
    </p>
  );
}

function AccountRow({
  account,
  onOpen,
  outdated,
}: {
  account: AccountView;
  onOpen: (open: Open) => void;
  outdated: boolean;
}) {
  const cell = "border-t border-border/60 py-1.5 align-top";
  const details = [
    account.institution,
    account.interest_rate !== undefined &&
      `${percent(account.interest_rate, 2)} interest`,
    account.note,
  ].filter(Boolean);
  return (
    <tr>
      <td className={cn(cell, "pl-4")}>
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <span>{account.name}</span>
          {account.emergency_fund && (
            <Badge variant="secondary">
              <ShieldCheck aria-hidden />
              Emergency fund
            </Badge>
          )}
          {account.shared && (
            <Badge variant="secondary">
              <Users aria-hidden />
              Joint, not counted
            </Badge>
          )}
        </span>
        <span className="block text-muted-foreground text-xs">
          {details.join(" · ")}
        </span>
      </td>
      <td className={cn(cell, "px-2 text-right")}>
        <LinkButton
          className={cn(
            "font-semibold",
            account.shared && "text-muted-foreground"
          )}
          onClick={() => onOpen({ account, what: "balance" })}
          title={`Update the balance of ${account.name}`}
        >
          {account.balance === undefined ? (
            "Enter balance"
          ) : (
            <Amount value={account.balance} />
          )}
        </LinkButton>
        <span className="block whitespace-nowrap text-muted-foreground text-xs">
          {outdated ? (
            <Status state="warning">
              {date(account.balance_date)}, outdated
            </Status>
          ) : (
            account.balance_date && date(account.balance_date)
          )}
        </span>
      </td>
      <td className={cn(cell, "w-8 pr-3")}>
        <Button
          aria-label={`Edit ${account.name}`}
          onClick={() => onOpen({ account, what: "account" })}
          size="icon-xs"
          variant="ghost"
        >
          <Pencil aria-hidden />
        </Button>
      </td>
    </tr>
  );
}
