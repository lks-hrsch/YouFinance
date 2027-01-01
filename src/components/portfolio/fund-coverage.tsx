"use client";

import { Upload } from "lucide-react";
import { useState } from "react";
import Meter from "@/components/shared/meter";
import Panel from "@/components/shared/panel";
import { Empty } from "@/components/shared/states";
import { Button } from "@/components/ui/button";
import { date, euro, percent, plain } from "@/lib/format";
import type { FundCoverage } from "@/models/typeshare_definitions";
import ImportHoldings from "./import-holdings";

/** How much of each fund is known, and where to add the rest. */
export default function Funds({ funds }: { funds: FundCoverage[] }) {
  const [importing, setImporting] = useState<FundCoverage>();
  return (
    <Panel
      description="How much of each fund is broken down into companies"
      title="Funds"
    >
      {funds.length === 0 && <Empty>No funds in the portfolio.</Empty>}
      <ul className="divide-y">
        {funds.map((fund) => (
          <li
            className="py-3 first:pt-1 last:pb-0"
            key={fund.isin ?? fund.name}
          >
            <div className="flex items-start justify-between gap-3">
              <div className="min-w-0 text-[13px]">
                <p className="font-medium">{fund.name}</p>
                <p className="text-muted-foreground text-xs">
                  {euro(fund.value)}
                  {fund.isin && ` · ${fund.isin}`}
                </p>
              </div>
              <Button
                disabled={!fund.isin}
                onClick={() => setImporting(fund)}
                size="xs"
                title={
                  fund.isin
                    ? "Import what this fund consists of"
                    : "Only possible for a fund with an ISIN"
                }
                variant="outline"
              >
                <Upload aria-hidden />
                Import holdings
              </Button>
            </div>
            <Meter
              className="mt-2"
              label={`${fund.name}: broken down`}
              value={fund.covered}
            />
            <p className="mt-1 text-muted-foreground text-xs">
              {fund.holdings > 0 ? (
                <>
                  {percent(fund.covered)} known from {plain(fund.holdings)}{" "}
                  holdings
                  {fund.holdings_as_of && ` as of ${date(fund.holdings_as_of)}`}
                  {fund.holdings_source && `, ${fund.holdings_source}`}
                </>
              ) : (
                "No holdings imported yet"
              )}
              {fund.unresolved > 0 && (
                <span className="block">
                  {euro(fund.unresolved)} not broken down
                </span>
              )}
            </p>
          </li>
        ))}
      </ul>
      {importing && (
        <ImportHoldings
          fund={importing}
          onClose={() => setImporting(undefined)}
        />
      )}
    </Panel>
  );
}
