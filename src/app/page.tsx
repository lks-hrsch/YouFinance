"use client";

import { ArrowRight } from "lucide-react";
import Link from "next/link";
import type { ReactNode } from "react";
import { ReserveSummary } from "@/components/budget/bills-account";
import GoalProgress from "@/components/goals/progress";
import Evaluations from "@/components/overview/evaluations";
import FirstSteps from "@/components/overview/first-steps";
import Hints from "@/components/overview/hints";
import IncomeSplit from "@/components/overview/income-split";
import KeyFigures from "@/components/overview/key-figures";
import UntilPayday from "@/components/overview/until-payday";
import Amount from "@/components/shared/amount";
import BarList from "@/components/shared/bar-list";
import DueDate from "@/components/shared/due-date";
import PageHeader from "@/components/shared/page-header";
import Panel from "@/components/shared/panel";
import { Empty, Loaded } from "@/components/shared/states";
import HistoryChart from "@/components/wealth/history-chart";
import TaxSummary from "@/components/wealth/tax-summary";
import { date, longMonth } from "@/lib/format";
import { useTool } from "@/lib/tools";
import type {
  AccountView,
  OverviewView,
  UpcomingPayment,
} from "@/models/typeshare_definitions";

export default function OverviewPage() {
  const overview = useTool("overview", {});
  return (
    <Loaded state={overview}>
      {(data) =>
        data.has_plan ? <Overview overview={data} /> : <FirstSteps />
      }
    </Loaded>
  );
}

function Overview({ overview }: { overview: OverviewView }) {
  const budget = useTool("budget", { month: overview.month });
  return (
    <>
      <PageHeader title={longMonth(overview.month)} />
      <div className="grid gap-4">
        <KeyFigures overview={overview} />
        <Hints hints={overview.hints} />
        <PaydayPanel />
        <div className="grid gap-4 lg:grid-cols-2">
          <Panel
            actions={<More href="/budget">Budget</More>}
            description="Per month, my share"
            title="Where the income goes"
          >
            <Loaded state={budget}>
              {(data) => <IncomeSplit budget={data} />}
            </Loaded>
            <h3 className="mt-5 mb-2 border-t pt-4 font-semibold text-[13px]">
              Expenses by area of life
            </h3>
            <BarList empty="No expenses yet." slices={overview.by_area} />
          </Panel>
          <div className="grid min-w-0 content-start gap-4">
            <Panel
              actions={<More href="/wealth">Wealth</More>}
              title="Net worth"
            >
              <HistoryChart
                height={230}
                history={overview.history}
                simple
                withoutThings={overview.assets !== 0}
              />
            </Panel>
            <Panel actions={<More href="/goals">Goals</More>} title="Next goal">
              {overview.next_goal ? (
                <div className="space-y-2">
                  <p className="font-medium">{overview.next_goal.goal.text}</p>
                  <GoalProgress view={overview.next_goal} />
                </div>
              ) : (
                <Empty>No open goal.</Empty>
              )}
            </Panel>
          </div>
        </div>
        <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
          <Panel
            actions={<More href="/budget#bills">Bills</More>}
            description="For all bills that do not come every month"
            title={overview.reserve.account ?? "Bills account"}
          >
            <ReserveSummary reserve={overview.reserve} />
          </Panel>
          <Panel
            className="xl:row-span-2"
            description="Within the next 60 days"
            title="Upcoming bills"
          >
            <UpcomingBills payments={overview.upcoming_payments} />
          </Panel>
          <Panel
            actions={<More href="/wealth">By bank</More>}
            title="Saver's allowance"
          >
            <TaxSummary taxes={overview.taxes} />
          </Panel>
          <Panel
            description="Shown, but not counted as mine"
            title="Joint accounts"
          >
            <JointAccounts accounts={overview.shared_accounts} />
          </Panel>
          <Panel
            description="Questions answered earlier, e.g. by your agent"
            title="Saved evaluations"
          >
            <Evaluations evaluations={overview.evaluations} />
          </Panel>
        </div>
      </div>
    </>
  );
}

/** Only there if there are transactions; without them nothing is known about the next weeks. */
function PaydayPanel() {
  const known = useTool("transactions", { limit: 0 });
  const payday = useTool("until_payday", {});
  if (!known.data || known.data.known_days.length === 0) {
    return null;
  }
  const income = payday.data?.income;
  return (
    <Panel
      actions={<More href="/transactions#recurring">Recurring payments</More>}
      description={income && `When ${income} pays`}
      title="Until payday"
    >
      <Loaded state={payday}>{(data) => <UntilPayday view={data} />}</Loaded>
    </Panel>
  );
}

function More({ children, href }: { children: ReactNode; href: string }) {
  return (
    <Link
      className="inline-flex items-center gap-1 rounded-sm text-muted-foreground text-xs underline-offset-4 outline-none hover:text-foreground hover:underline focus-visible:ring-2 focus-visible:ring-ring"
      href={href}
    >
      {children}
      <ArrowRight aria-hidden className="size-3" />
    </Link>
  );
}

const SHOWN_BILLS = 12;

function UpcomingBills({ payments }: { payments: UpcomingPayment[] }) {
  if (payments.length === 0) {
    return (
      <Empty>
        Nothing due. Bills show up here once their due date is known, from the
        transactions or because you entered it.
      </Empty>
    );
  }
  return (
    <>
      <ul className="space-y-1 text-[13px]">
        {payments.slice(0, SHOWN_BILLS).map((payment) => (
          <li
            className="grid grid-cols-[4.25rem_minmax(0,1fr)_auto] gap-2"
            key={`${payment.id} ${payment.date}`}
          >
            <span className="text-muted-foreground tabular-nums">
              <DueDate
                day={payment.date}
                fromTransactions={payment.due_from_transactions}
                withoutYear={Number(payment.date.slice(0, 4))}
              />
            </span>
            <span className="truncate">{payment.name}</span>
            <Amount className="font-medium" value={payment.amount} />
          </li>
        ))}
      </ul>
      {payments.length > SHOWN_BILLS && (
        <p className="mt-2 text-muted-foreground text-xs">
          and {payments.length - SHOWN_BILLS} more until{" "}
          {date(payments.at(-1).date)}
        </p>
      )}
    </>
  );
}

function JointAccounts({ accounts }: { accounts: AccountView[] }) {
  if (accounts.length === 0) {
    return <Empty>None. Mark an account as joint on the Wealth page.</Empty>;
  }
  return (
    <ul className="space-y-1.5 text-[13px]">
      {accounts.map((account) => (
        <li className="flex justify-between gap-3" key={account.id}>
          <span className="min-w-0">
            <span className="block">{account.name}</span>
            <span className="block text-muted-foreground text-xs">
              {account.balance_date
                ? `as of ${date(account.balance_date)}`
                : "no balance yet"}
            </span>
          </span>
          <Amount className="font-medium" value={account.balance} />
        </li>
      ))}
    </ul>
  );
}
