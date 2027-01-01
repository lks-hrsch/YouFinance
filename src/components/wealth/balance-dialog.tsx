"use client";

import { useState } from "react";
import { AmountField, DateField } from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import { date, euro, today } from "@/lib/format";
import { callTool } from "@/lib/tools";
import {
  AccountKind,
  type AccountView,
  type Day,
} from "@/models/typeshare_definitions";

interface BalanceDialogProps {
  account: AccountView;
  onClose: () => void;
}

export default function BalanceDialog({
  account,
  onClose,
}: BalanceDialogProps) {
  const [amount, setAmount] = useState<number>();
  const [day, setDay] = useState<Day | undefined>(today);
  const isLoan = account.kind === AccountKind.Loan;
  return (
    <FormDialog
      className="sm:max-w-sm"
      description={
        account.balance === undefined
          ? "No balance recorded yet"
          : `So far ${euro(account.balance)}, as of ${date(account.balance_date)}`
      }
      onClose={onClose}
      onSubmit={() =>
        callTool("set_balance", {
          account: account.name,
          // debts are stored as negative balances, whichever way they were typed
          amount: isLoan ? -Math.abs(amount) : amount,
          date: day,
        })
      }
      submit="Save"
      title={`Balance: ${account.name}`}
    >
      <AmountField
        label={isLoan ? "Remaining debt" : "Balance"}
        onChange={setAmount}
        required
        value={amount}
      />
      <DateField
        hint="Earlier balances are kept for the history"
        label="On"
        onChange={setDay}
        required
        value={day}
      />
    </FormDialog>
  );
}
