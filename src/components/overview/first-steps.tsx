import AgentBox from "@/components/plan/agent-box";
import ImportPlan from "@/components/plan/import-plan";
import Panel from "@/components/shared/panel";

/** Shown until there is a plan: the two ways to get one. */
export default function FirstSteps() {
  return (
    <div className="mx-auto max-w-4xl py-10">
      <h1 className="font-semibold text-3xl tracking-tight">No plan yet</h1>
      <p className="mt-2 mb-6 max-w-2xl text-muted-foreground">
        Your plan is your budget, pots, accounts, portfolio and goals. Once it
        is here, this page shows what is left each month, what to transfer on
        payday and how far you are. There are two ways to fill it.
      </p>
      <div className="grid items-start gap-4 md:grid-cols-2">
        <Panel
          description="Everything at once, from a JSON file"
          title="Import a plan file"
        >
          <div className="space-y-3 text-sm">
            <p>
              The file is checked first, and you see what is in it before
              anything is stored. To look around, take{" "}
              <code className="font-mono text-[13px]">
                doc/examples/demo-plan.json
              </code>{" "}
              from the repository.
            </p>
            <ImportPlan />
          </div>
        </Panel>
        <AgentBox />
      </div>
      <p className="mt-6 text-muted-foreground text-sm">
        You can also enter single items on the Budget and Wealth pages.
      </p>
    </div>
  );
}
