"use client";

import Panel from "@/components/shared/panel";
import { Loaded } from "@/components/shared/states";
import { useTool } from "@/lib/tools";
import AgentBox from "./agent-box";
import ExportPlan from "./export-plan";
import ImportPlan from "./import-plan";
import SettingsForm from "./settings-form";

/** The plan as a file, and the assumptions behind its figures. */
export default function PlanSettings() {
  const settings = useTool("settings", {});
  const accounts = useTool("accounts", {});
  const pots = useTool("pots", {});
  const tools = [settings, accounts, pots];
  const form = {
    data: tools.every((tool) => tool.data) ? settings.data : undefined,
    error: tools.find((tool) => tool.error)?.error,
    loading: settings.loading,
    reload: () => {
      for (const tool of tools) {
        tool.reload();
      }
    },
  };
  return (
    <div className="grid gap-4">
      <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
        <Panel
          description="The file is checked before anything is stored"
          title="Import a plan file"
        >
          <ImportPlan />
        </Panel>
        <Panel
          description="A backup, or to edit it in bulk and import it again"
          title="Export the plan"
        >
          <ExportPlan />
        </Panel>
        <AgentBox />
      </div>
      <Loaded state={form}>
        {(data) => (
          <SettingsForm
            accounts={accounts.data.accounts
              .filter((account) => !account.hidden)
              .map((account) => account.name)}
            // starts again with what was stored, also if an agent changed it
            key={JSON.stringify(data)}
            pots={pots.data.pots.map(({ pot }) => pot.name)}
            settings={data}
          />
        )}
      </Loaded>
    </div>
  );
}
