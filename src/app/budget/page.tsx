"use client";

import { Plus } from "lucide-react";
import { useEffect, useState } from "react";
import BillsAccount from "@/components/budget/bills-account";
import BudgetTable from "@/components/budget/budget-table";
import ItemEditor, { type Editing } from "@/components/budget/item-editor";
import MonthSwitcher from "@/components/budget/month-switcher";
import { PotsPanel, TransfersPanel } from "@/components/budget/transfers";
import UpcomingChanges from "@/components/budget/upcoming-changes";
import YearlyCosts, { BillCalendar } from "@/components/budget/yearly-costs";
import BarList from "@/components/shared/bar-list";
import Panel from "@/components/shared/panel";
import { Loaded } from "@/components/shared/states";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { today } from "@/lib/format";
import { useTool } from "@/lib/tools";
import { ItemKind, type Month } from "@/models/typeshare_definitions";

const TABS = {
  plan: "Plan",
  transfers: "Transfers",
  bills: "Bills & yearly costs",
};

export default function BudgetPage() {
  const [tab, setTab] = useState("plan");
  const [month, setMonth] = useState<Month>(() => today().slice(0, 7));
  const [editing, setEditing] = useState<Editing>();
  const edit = (id: number, inMonth = month) =>
    setEditing({ id, month: inMonth });

  // other pages link to a tab, e.g. /budget#bills
  useEffect(() => {
    const linked = window.location.hash.slice(1);
    if (linked in TABS) {
      setTab(linked);
    }
  }, []);

  return (
    <>
      <Tabs className="gap-4" onValueChange={setTab} value={tab}>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
            <h1 className="font-semibold text-2xl tracking-tight">Budget</h1>
            <TabsList>
              {Object.entries(TABS).map(([value, label]) => (
                <TabsTrigger key={value} value={value}>
                  {label}
                </TabsTrigger>
              ))}
            </TabsList>
          </div>
          <div className="flex items-center gap-2">
            <MonthSwitcher month={month} onChange={setMonth} />
            <Button
              onClick={() => setEditing({ start: { kind: ItemKind.Expense } })}
              size="sm"
            >
              <Plus aria-hidden />
              Add item
            </Button>
          </div>
        </div>
        <TabsContent value="plan">
          <PlanTab month={month} onEdit={edit} onStart={setEditing} />
        </TabsContent>
        <TabsContent value="transfers">
          <TransfersTab month={month} />
        </TabsContent>
        <TabsContent value="bills">
          <BillsTab month={month} onEdit={edit} />
        </TabsContent>
      </Tabs>
      {editing && (
        <ItemEditor editing={editing} onClose={() => setEditing(undefined)} />
      )}
    </>
  );
}

interface TabProps {
  month: Month;
  onEdit: (id: number, month?: Month) => void;
}

function PlanTab({
  month,
  onEdit,
  onStart,
}: TabProps & { onStart: (editing: Editing) => void }) {
  const budget = useTool("budget", { month });
  const transfers = useTool("transfers", { month });
  return (
    <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_22.5rem] xl:grid-cols-[minmax(0,1fr)_24rem]">
      <Panel flush>
        <Loaded state={budget}>
          {(data) => (
            <BudgetTable
              budget={data}
              onAdd={(start) => onStart({ start })}
              onEdit={(line) => onEdit(line.id)}
            />
          )}
        </Loaded>
      </Panel>
      <div className="grid min-w-0 gap-4">
        <Loaded state={transfers}>
          {(data) => <TransfersPanel transfers={data} />}
        </Loaded>
        <Loaded className="grid gap-4" state={budget}>
          {(data) => (
            <>
              <Panel
                description="Per month, my share"
                title="Expenses by area of life"
              >
                <BarList empty="No expenses yet." slices={data.by_area} />
              </Panel>
              <UpcomingChanges
                changes={data.upcoming_changes}
                onEditItem={(id, date) => onEdit(id, date.slice(0, 7))}
              />
            </>
          )}
        </Loaded>
      </div>
    </div>
  );
}

function TransfersTab({ month }: { month: Month }) {
  const transfers = useTool("transfers", { month });
  return (
    <Loaded state={transfers}>
      {(data) => <PotsPanel transfers={data} />}
    </Loaded>
  );
}

function BillsTab({ month, onEdit }: TabProps) {
  const reserve = useTool("reserve_target", {});
  const costs = useTool("yearly_costs", { month });
  return (
    <div className="grid gap-4">
      <div className="grid items-start gap-4 lg:grid-cols-2">
        <Loaded state={reserve}>
          {(data) => (
            <BillsAccount
              onEditItem={(id) => onEdit(id, data.date.slice(0, 7))}
              reserve={data}
            />
          )}
        </Loaded>
        <Loaded state={costs}>
          {(data) => <BillCalendar costs={data} key={data.month} />}
        </Loaded>
      </div>
      <Loaded state={costs}>
        {(data) => <YearlyCosts costs={data} onEditItem={onEdit} />}
      </Loaded>
    </div>
  );
}
