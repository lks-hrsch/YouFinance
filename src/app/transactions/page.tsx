"use client";

import { Upload } from "lucide-react";
import { useState } from "react";
import ItemEditor, { type Editing } from "@/components/budget/item-editor";
import RecurringTab from "@/components/recurring/recurring-tab";
import { Loaded } from "@/components/shared/states";
import { type Filter, NO_FILTER } from "@/components/transactions/filter";
import ImportStatement from "@/components/transactions/import-statement";
import NoTransactions from "@/components/transactions/no-transactions";
import TransactionsTab from "@/components/transactions/transactions-tab";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { useTab } from "@/lib/tabs";
import { useTool } from "@/lib/tools";

const TABS = {
  all: "All transactions",
  recurring: "Recurring payments",
};

export default function TransactionsPage() {
  const [tab, setTab] = useTab(TABS, "all");
  const [filter, setFilter] = useState<Filter>(NO_FILTER);
  const [importing, setImporting] = useState(false);
  const [editing, setEditing] = useState<Editing>();
  // only which accounts have transactions
  const known = useTool("transactions", { limit: 0 });

  const showItem = (budgetItem: string) => {
    setFilter({ ...NO_FILTER, budgetItem, period: "all" });
    setTab("all");
  };

  return (
    <>
      <Tabs className="gap-4" onValueChange={setTab} value={tab}>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
            <h1 className="font-semibold text-2xl tracking-tight">
              Transactions
            </h1>
            <TabsList>
              {Object.entries(TABS).map(([value, label]) => (
                <TabsTrigger key={value} value={value}>
                  {label}
                </TabsTrigger>
              ))}
            </TabsList>
          </div>
          {known.data?.known_days.length > 0 && (
            <Button onClick={() => setImporting(true)} size="sm">
              <Upload aria-hidden />
              Import statement
            </Button>
          )}
        </div>
        <Loaded state={known}>
          {({ known_days }) =>
            known_days.length === 0 ? (
              <NoTransactions onImport={() => setImporting(true)} />
            ) : (
              <>
                <TabsContent value="all">
                  <TransactionsTab
                    accounts={known_days}
                    filter={filter}
                    onFilter={setFilter}
                  />
                </TabsContent>
                <TabsContent value="recurring">
                  <RecurringTab onEdit={setEditing} onShowItem={showItem} />
                </TabsContent>
              </>
            )
          }
        </Loaded>
      </Tabs>
      {importing && <ImportStatement onClose={() => setImporting(false)} />}
      {editing && (
        <ItemEditor editing={editing} onClose={() => setEditing(undefined)} />
      )}
    </>
  );
}
