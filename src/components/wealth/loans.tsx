import Panel from "@/components/shared/panel";
import { Empty } from "@/components/shared/states";
import { date, euro, months, percent, shortMonth } from "@/lib/format";
import type { LoansView, LoanView } from "@/models/typeshare_definitions";

export default function Loans({ loans }: { loans: LoansView }) {
  return (
    <Panel
      actions={
        loans.loans.length > 1 && (
          <span className="font-semibold text-sm">{euro(loans.total)}</span>
        )
      }
      title="Loans"
    >
      {loans.loans.length === 0 ? (
        <Empty>No loans.</Empty>
      ) : (
        <ul className="divide-y">
          {loans.loans.map((loan) => (
            <li className="py-3 first:pt-0 last:pb-0" key={loan.account_id}>
              <Loan loan={loan} />
            </li>
          ))}
        </ul>
      )}
    </Panel>
  );
}

function payoff(loan: LoanView): string {
  if (loan.months_left === 0) {
    return "yes";
  }
  if (loan.paid_off) {
    return `${shortMonth(loan.paid_off)}, in ${months(loan.months_left)}`;
  }
  return loan.remaining !== undefined && loan.monthly_payment > 0
    ? "not within 50 years, the payment is too small"
    : "unknown";
}

function Loan({ loan }: { loan: LoanView }) {
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-baseline justify-between gap-x-4">
        <p>
          <span className="font-medium">{loan.name}</span>{" "}
          <span className="text-muted-foreground text-xs">
            {[loan.institution, loan.shared && "joint, not counted"]
              .filter(Boolean)
              .join(" · ")}
          </span>
        </p>
        <p>
          <span className="font-semibold text-lg">{euro(loan.remaining)}</span>{" "}
          <span className="text-muted-foreground text-xs">
            left{loan.balance_date && ` on ${date(loan.balance_date)}`}
          </span>
        </p>
      </div>
      <dl className="grid grid-cols-2 gap-x-6 gap-y-1.5 text-[13px] sm:grid-cols-[1.4fr_1.1fr_0.8fr_1.1fr]">
        <Fact label="Paid off">{payoff(loan)}</Fact>
        <Fact label="Payment">
          {loan.monthly_payment === undefined
            ? "not entered"
            : `${euro(loan.monthly_payment)} a month`}
        </Fact>
        <Fact label="Interest rate">{percent(loan.interest_rate, 2)}</Fact>
        <Fact label="Interest until the end">
          {euro(loan.interest_until_end)}
        </Fact>
      </dl>
      {loan.schedule.length > 0 && (
        <details className="text-[13px]">
          <summary className="w-fit cursor-pointer rounded-sm text-muted-foreground text-xs outline-none focus-visible:ring-2 focus-visible:ring-ring">
            Remaining debt year by year
          </summary>
          <ul className="mt-2 max-w-xs space-y-0.5">
            {loan.schedule.map((point) => (
              <li className="flex justify-between gap-4" key={point.month}>
                <span>{shortMonth(point.month)}</span>
                <span className="tabular-nums">{euro(point.remaining)}</span>
              </li>
            ))}
          </ul>
        </details>
      )}
      {loan.note && (
        <p className="text-muted-foreground text-xs">{loan.note}</p>
      )}
    </div>
  );
}

function Fact({ children, label }: { children: string; label: string }) {
  return (
    <div>
      <dt className="text-muted-foreground text-xs">{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}
