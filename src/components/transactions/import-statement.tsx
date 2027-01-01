"use client";

import { useId, useState } from "react";
import { ChoiceField } from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import { Loaded } from "@/components/shared/states";
import Status from "@/components/shared/status";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { base64 } from "@/lib/files";
import { date, plain } from "@/lib/format";
import { callTool, useTool } from "@/lib/tools";
import {
  AccountKind,
  type TransactionsSummary,
} from "@/models/typeshare_definitions";

/** Accounts without statements that this app can read */
const WITHOUT_STATEMENTS = [
  AccountKind.Depot,
  AccountKind.Crypto,
  AccountKind.Loan,
];

/** Adds the transactions of a bank statement, and says what happened with them. */
export default function ImportStatement({ onClose }: { onClose: () => void }) {
  const id = useId();
  const accounts = useTool("accounts", {});
  const [account, setAccount] = useState<number>();
  const [file, setFile] = useState<File>();
  const [summary, setSummary] = useState<TransactionsSummary>();

  const submit = async () => {
    if (summary) {
      return;
    }
    setSummary(
      await callTool("import_transactions", {
        account: String(account),
        content_base64: await base64(file),
      })
    );
    return false;
  };
  const another = () => {
    setSummary(undefined);
    setFile(undefined);
  };

  return (
    <FormDialog
      cancel={!summary}
      extra={
        summary && (
          <Button onClick={another} type="button" variant="outline">
            Import another file
          </Button>
        )
      }
      onClose={onClose}
      onSubmit={submit}
      submit={summary ? "Done" : "Import"}
      title={summary ? "Statement imported" : "Import a bank statement"}
    >
      {summary ? (
        <Result summary={summary} />
      ) : (
        <>
          <p className="text-muted-foreground text-sm">
            Download the transactions of an account in your online banking.
            Statements may overlap: what is here already is not added again.
          </p>
          <Loaded state={accounts}>
            {(data) => (
              <ChoiceField<number>
                hint="A new one is added on the Wealth page"
                label="Account"
                none="Choose …"
                onChange={setAccount}
                options={data.accounts
                  .filter(
                    ({ hidden, kind }) =>
                      !(hidden || WITHOUT_STATEMENTS.includes(kind))
                  )
                  .map(({ id: value, name }) => ({ label: name, value }))}
                required
                value={account}
              />
            )}
          </Loaded>
          <div className="space-y-1.5">
            <Label className="text-[13px]" htmlFor={id}>
              File
            </Label>
            <Input
              accept=".csv,.txt,.sta,.mta,.mt940,.940"
              aria-describedby={`${id}-hint`}
              id={id}
              onChange={(event) => setFile(event.target.files[0])}
              required
              type="file"
            />
            <p className="text-muted-foreground text-xs" id={`${id}-hint`}>
              MT940, or CSV with a column “IBAN Auftragskonto”. Your agent can
              read any other format, also a PDF, and add what is in it.
            </p>
          </div>
        </>
      )}
    </FormDialog>
  );
}

function count(number: number): string {
  return number === 1 ? "1 transaction" : `${plain(number)} transactions`;
}

function Result({ summary }: { summary: TransactionsSummary }) {
  const { account, added, already_there, first, last, read, warnings } =
    summary;
  return (
    <div className="space-y-3 text-sm">
      {read === 0 ? (
        <Status state="warning">There are no transactions in this file.</Status>
      ) : (
        <Status state={added > 0 ? "good" : "info"}>
          {added > 0
            ? `${count(added)} added to ${account}.`
            : `Nothing new for ${account}.`}{" "}
          The file has {count(read)} from {date(first)} to {date(last)}
          {already_there > 0 &&
            (added > 0
              ? `; ${plain(already_there)} were there already`
              : ", and all of them were there already")}
          .
        </Status>
      )}
      {warnings.length > 0 && (
        <div>
          <p className="mb-1 font-medium">Please check</p>
          <ul className="space-y-1">
            {warnings.map((warning) => (
              <li key={warning}>
                <Status state="warning">{warning}</Status>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}
