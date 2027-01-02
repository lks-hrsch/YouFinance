"use client";

import Panel from "@/components/shared/panel";
import { Loaded } from "@/components/shared/states";
import Accounts from "@/components/wealth/accounts";
import Assets from "@/components/wealth/assets";
import EmergencyFund from "@/components/wealth/emergency-fund";
import HistoryChart from "@/components/wealth/history-chart";
import Loans from "@/components/wealth/loans";
import NetWorth from "@/components/wealth/net-worth";
import TaxAllowance from "@/components/wealth/tax-allowance";
import { useTool } from "@/lib/tools";

export default function WealthPage() {
  const wealth = useTool("wealth", {});
  const loans = useTool("loans", {});
  return (
    <>
      <h1 className="mb-4 font-semibold text-2xl tracking-tight">Wealth</h1>
      <Loaded state={wealth}>
        {(data) => (
          <div className="grid gap-4">
            <div className="grid gap-4 lg:grid-cols-[22rem_minmax(0,1fr)]">
              <NetWorth wealth={data} />
              <Panel title="Month by month">
                <HistoryChart
                  height={250}
                  history={data.history}
                  unknownBefore={data.unknown_before}
                  withoutThings={data.assets !== 0}
                />
              </Panel>
            </div>
            <div className="grid items-start gap-4 lg:grid-cols-2">
              <div className="grid min-w-0 gap-4">
                <Accounts wealth={data} />
                <TaxAllowance />
              </div>
              <div className="grid min-w-0 gap-4">
                <EmergencyFund fund={data.emergency_fund} />
                <Loaded state={loans}>
                  {(loanData) => <Loans loans={loanData} />}
                </Loaded>
                <Assets wealth={data} />
              </div>
            </div>
          </div>
        )}
      </Loaded>
    </>
  );
}
