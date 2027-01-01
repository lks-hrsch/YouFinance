import Panel from "@/components/shared/panel";

const COMMAND = "claude mcp add youfinance -- /path/to/youfinance-mcp";

/** How an agent gets the tools of the app. */
export default function AgentBox() {
  return (
    <Panel
      description="Everything on these pages is also a tool for your agent"
      title="Connect your agent"
    >
      <div className="space-y-3 text-sm">
        <p>
          The program{" "}
          <code className="font-mono text-[13px]">youfinance-mcp</code> offers
          the plan over MCP. It uses the same database as the app. Add it to
          your agent, for example to Claude Code:
        </p>
        <pre className="select-all whitespace-pre-wrap break-words rounded-md border bg-muted px-3 py-2 font-mono text-[13px]">
          {COMMAND}
        </pre>
        <p className="text-muted-foreground">
          Then ask “How much do I spend on housing?” or “Enter my insurance from
          this letter”. Bank connections and their credentials are not offered.
        </p>
      </div>
    </Panel>
  );
}
