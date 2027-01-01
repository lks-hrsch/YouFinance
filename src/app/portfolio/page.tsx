"use client";

import { Search } from "lucide-react";
import { useDeferredValue, useState } from "react";
import BreakdownTable, {
  rowsShown,
} from "@/components/portfolio/breakdown-table";
import Funds from "@/components/portfolio/fund-coverage";
import Positions from "@/components/portfolio/positions";
import BarList from "@/components/shared/bar-list";
import Panel from "@/components/shared/panel";
import { Loaded } from "@/components/shared/states";
import { Input } from "@/components/ui/input";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { euro } from "@/lib/format";
import { useTool } from "@/lib/tools";
import { BreakdownBy } from "@/models/typeshare_definitions";

const GROUPS = [
  { label: "Companies", value: BreakdownBy.Company },
  { label: "Funds", value: BreakdownBy.Fund },
  { label: "Countries", value: BreakdownBy.Country },
  { label: "Sectors", value: BreakdownBy.Sector },
  { label: "Asset classes", value: BreakdownBy.AssetClass },
];

const STEP = 50;

export default function PortfolioPage() {
  const [by, setBy] = useState(BreakdownBy.Company);
  const [text, setText] = useState("");
  const [limit, setLimit] = useState(STEP);
  const search = useDeferredValue(text.trim());
  const breakdown = useTool("breakdown", {
    by,
    limit,
    search: search || undefined,
  });
  const positions = useTool("positions", {});
  const total = breakdown.data?.total;

  return (
    <div className="grid gap-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="font-semibold text-2xl tracking-tight">Portfolio</h1>
          <p className="text-muted-foreground text-sm">
            What I really own, with every fund broken down into its companies
          </p>
        </div>
        {total !== undefined && (
          <p className="text-right">
            <span className="block font-semibold text-3xl tracking-tight">
              {euro(total)}
            </span>
            {breakdown.data.unresolved > 0 && (
              <span className="text-muted-foreground text-xs">
                {euro(breakdown.data.unresolved)} of it not broken down
              </span>
            )}
          </p>
        )}
      </div>
      <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_22.5rem] xl:grid-cols-[minmax(0,1fr)_24rem]">
        <Tabs
          className="min-w-0"
          onValueChange={(value) => {
            setBy(value as BreakdownBy);
            setLimit(STEP);
          }}
          value={by}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <TabsList>
              {GROUPS.map(({ label, value }) => (
                <TabsTrigger key={value} value={value}>
                  {label}
                </TabsTrigger>
              ))}
            </TabsList>
            <div className="relative w-64 max-w-full">
              <Search
                aria-hidden
                className="pointer-events-none absolute top-2.5 left-3 size-4 text-muted-foreground"
              />
              <Input
                aria-label="Search"
                className="bg-card pl-9"
                onChange={(event) => {
                  setText(event.target.value);
                  setLimit(STEP);
                }}
                placeholder="Name, ISIN or ticker"
                type="search"
                value={text}
              />
            </div>
          </div>
          <TabsContent value={by}>
            <Panel flush>
              <Loaded state={breakdown}>
                {(data) => (
                  <>
                    <p className="px-4 pt-3 text-muted-foreground text-xs">
                      {rowsShown(data, search)}
                    </p>
                    <BreakdownTable
                      breakdown={data}
                      onMore={() => setLimit(limit + STEP)}
                      search={search}
                    />
                  </>
                )}
              </Loaded>
            </Panel>
          </TabsContent>
        </Tabs>
        <div className="grid min-w-0 gap-4">
          <Loaded state={breakdown}>
            {(data) => <Funds funds={data.funds} />}
          </Loaded>
          <Loaded className="grid gap-4" state={positions}>
            {(data) => (
              <>
                <Panel title="By kind">
                  <BarList empty="No positions yet." slices={data.by_kind} />
                </Panel>
                <Panel title="By account">
                  <BarList empty="No positions yet." slices={data.by_account} />
                </Panel>
              </>
            )}
          </Loaded>
        </div>
      </div>
      <Loaded state={positions}>
        {(data) => <Positions positions={data} />}
      </Loaded>
    </div>
  );
}
