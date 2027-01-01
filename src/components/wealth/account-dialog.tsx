"use client";

import { useState } from "react";
import {
  AmountField,
  CheckField,
  ChoiceField,
  DateField,
  PercentField,
  TextField,
} from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import { changes } from "@/lib/changes";
import { ACCOUNT_KINDS } from "@/lib/labels";
import { callTool, sameName } from "@/lib/tools";
import {
  type Account,
  AccountKind,
  type AccountView,
} from "@/models/typeshare_definitions";
import EnteredBalances from "./entered-balances";

interface AccountDialogProps {
  /** Leave out to create an account */
  account?: AccountView;
  onClose: () => void;
}

type Details = Omit<Account, "balances">;

function details(account: AccountView): Details {
  const { balance, balance_date, balance_source, id, ...entered } = account;
  return entered;
}

/** The tool would change an account that has this name already. */
async function add(account: Partial<Details>) {
  const { accounts } = await callTool("accounts", {});
  const same = accounts.find(({ name }) => sameName(name, account.name));
  if (same) {
    throw new Error(
      same.hidden
        ? `There is already an account named “${same.name}”, but it is hidden. Choose it under “Hidden” below the accounts to show it again.`
        : `There is already an account named “${same.name}”. Choose it in the list to change it.`
    );
  }
  await callTool("set_account", account);
}

export default function AccountDialog({
  account,
  onClose,
}: AccountDialogProps) {
  const [before] = useState<Partial<Details>>(() =>
    account ? details(account) : { kind: AccountKind.Checking }
  );
  const [draft, setDraft] = useState(before);
  const set = (change: Partial<Details>) =>
    setDraft((previous) => ({ ...previous, ...change }));
  const isLoan = draft.kind === AccountKind.Loan;

  return (
    <FormDialog
      onClose={onClose}
      onSubmit={() =>
        account
          ? callTool("set_account", {
              ...changes(before, draft),
              id: account.id,
            })
          : add(draft)
      }
      submit={account ? "Save" : "Add"}
      title={account ? account.name : "Add an account"}
    >
      <div className="grid gap-4 sm:grid-cols-2">
        <TextField
          className="sm:col-span-2"
          label="Name"
          onChange={(name) => set({ name })}
          required
          value={draft.name}
        />
        <ChoiceField
          label="Kind"
          onChange={(kind) => set({ kind })}
          options={ACCOUNT_KINDS}
          value={draft.kind}
        />
        <TextField
          label="Bank or broker"
          onChange={(institution) => set({ institution })}
          value={draft.institution}
        />
        <PercentField
          hint="Per year"
          label="Interest rate"
          onChange={(interest_rate) => set({ interest_rate })}
          value={draft.interest_rate}
        />
        {isLoan && (
          <>
            <AmountField
              label="I pay back per month"
              min={0}
              onChange={(monthly_payment) => set({ monthly_payment })}
              value={draft.monthly_payment}
            />
            <DateField
              label="First payment"
              onChange={(payment_from) => set({ payment_from })}
              value={draft.payment_from}
            />
          </>
        )}
      </div>
      <div className="space-y-2">
        {!isLoan && (
          <CheckField
            label="Belongs to the emergency fund"
            onChange={(emergency_fund) => set({ emergency_fund })}
            value={draft.emergency_fund}
          />
        )}
        <CheckField
          hint="Shown, but not counted as mine"
          label="Joint account"
          onChange={(shared) => set({ shared })}
          value={draft.shared}
        />
        <CheckField
          hint="Left out everywhere, e.g. a closed account or a duplicate"
          label="Hide"
          onChange={(hidden) => set({ hidden })}
          value={draft.hidden}
        />
      </div>
      <TextField
        label="Note"
        multiline
        onChange={(note) => set({ note })}
        value={draft.note}
      />
      {account && <EnteredBalances account={account} />}
    </FormDialog>
  );
}
