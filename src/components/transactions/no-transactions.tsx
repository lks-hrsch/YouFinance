import { Upload } from "lucide-react";
import Link from "next/link";
import Panel from "@/components/shared/panel";
import { Button } from "@/components/ui/button";

/** Shown until there are transactions: the three ways to get them. */
export default function NoTransactions({ onImport }: { onImport: () => void }) {
  return (
    <div className="max-w-5xl py-4">
      <h2 className="font-semibold text-xl tracking-tight">
        No transactions yet
      </h2>
      <p className="mt-1 mb-5 max-w-2xl text-muted-foreground text-sm">
        Once they are here, you see what was paid to whom, which payments come
        back and when they are due next. Your budget then knows due dates and
        new prices by itself. There are three ways to get them.
      </p>
      <div className="grid items-stretch gap-4 md:grid-cols-3">
        <Panel
          description="A file from your online banking"
          title="Import a statement"
        >
          <div className="space-y-3 text-sm">
            <p>
              MT940 or CSV. To look around, take the made-up statements in{" "}
              <code className="break-words font-mono text-[13px]">
                doc/examples/transactions
              </code>{" "}
              from the repository.
            </p>
            <Button onClick={onImport} size="sm">
              <Upload aria-hidden />
              Import statement
            </Button>
          </div>
        </Panel>
        <Panel description="New transactions with Sync" title="Connect a bank">
          <div className="space-y-3 text-sm">
            <p>
              Add a provider and your accounts in the settings. Sync at the top
              right then fetches what is new.
            </p>
            <Button asChild size="sm" variant="outline">
              <Link href="/settings">Settings</Link>
            </Button>
          </div>
        </Panel>
        <Panel
          description="Any format, also a PDF"
          title="Let your agent do it"
        >
          <div className="space-y-3 text-sm">
            <p>
              Give your agent the statement and say “Add these transactions to
              my main account”. It uses the tool{" "}
              <code className="font-mono text-[13px]">import_transactions</code>
              .
            </p>
          </div>
        </Panel>
      </div>
    </div>
  );
}
