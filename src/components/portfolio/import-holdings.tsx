"use client";

import { useId, useState } from "react";
import { DateField, TextField } from "@/components/shared/fields";
import FormDialog from "@/components/shared/form-dialog";
import Status from "@/components/shared/status";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { date, percent, plain } from "@/lib/format";
import { callTool } from "@/lib/tools";
import type {
  Day,
  FundCoverage,
  HoldingsSummary,
} from "@/models/typeshare_definitions";

interface ImportHoldingsProps {
  fund: FundCoverage;
  onClose: () => void;
}

function base64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error);
    // data:<type>;base64,<content>
    reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
    reader.readAsDataURL(file);
  });
}

export default function ImportHoldings({ fund, onClose }: ImportHoldingsProps) {
  const id = useId();
  const [file, setFile] = useState<File>();
  const [asOf, setAsOf] = useState<Day>();
  const [source, setSource] = useState<string>();
  const [summary, setSummary] = useState<HoldingsSummary>();

  const submit = async () => {
    if (summary) {
      return;
    }
    setSummary(
      await callTool("import_fund_holdings", {
        as_of: asOf,
        content_base64: await base64(file),
        isin: fund.isin,
        source,
      })
    );
    return false;
  };

  return (
    <FormDialog
      cancel={!summary}
      description={fund.name}
      onClose={onClose}
      onSubmit={submit}
      submit={summary ? "Done" : "Import"}
      title={summary ? "Holdings imported" : "Import holdings"}
    >
      {summary ? (
        <Result summary={summary} />
      ) : (
        <>
          <p className="text-muted-foreground text-sm">
            The issuer publishes what the fund consists of, usually as “all
            holdings” or “full portfolio” on the page of the fund. Earlier
            holdings of this fund are replaced.
          </p>
          <div className="space-y-1.5">
            <Label className="text-[13px]" htmlFor={id}>
              File
            </Label>
            <Input
              accept=".csv,.tsv,.txt,.xlsx,.xls,.xml"
              id={id}
              onChange={(event) => setFile(event.target.files[0])}
              required
              type="file"
            />
            <p className="text-muted-foreground text-xs">
              CSV, TSV, XLSX or the .xls file of iShares
            </p>
          </div>
          <DateField
            hint="Only needed if the file does not say"
            label="As of"
            onChange={setAsOf}
            value={asOf}
          />
          <TextField
            hint="Say so if it is the file of another fund on the same index"
            label="Source"
            onChange={setSource}
            placeholder="e.g. website of the issuer"
            value={source}
          />
        </>
      )}
    </FormDialog>
  );
}

function Result({ summary }: { summary: HoldingsSummary }) {
  return (
    <div className="space-y-3 text-sm">
      <Status state="good">
        {plain(summary.holdings)} holdings explain{" "}
        {percent(summary.total_weight)} of the fund
        {summary.as_of && `, as of ${date(summary.as_of)}`}.{" "}
        {plain(summary.with_isin)} of them have an ISIN.
      </Status>
      {summary.warnings.length > 0 && (
        <div>
          <p className="mb-1 font-medium">Please check</p>
          <ul className="space-y-1">
            {summary.warnings.map((warning) => (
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
