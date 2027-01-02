import { CircleAlert } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import type { ToolState } from "@/lib/tools";
import { cn } from "@/lib/utils";

export function ErrorNote({
  message,
  onRetry,
}: {
  message: string;
  onRetry?: () => void;
}) {
  return (
    <div
      className="flex items-start gap-2 rounded-md border border-critical/30 bg-critical/5 p-3 text-sm"
      role="alert"
    >
      <CircleAlert className="mt-0.5 size-4 shrink-0 text-critical" />
      <p className="min-w-0 flex-1 break-words">{message}</p>
      {onRetry && (
        <Button onClick={onRetry} size="xs" variant="outline">
          Try again
        </Button>
      )}
    </div>
  );
}

export function Empty({ children }: { children: ReactNode }) {
  return <p className="py-2 text-muted-foreground text-sm">{children}</p>;
}

interface LoadedProps<Output> {
  children: (data: Output) => ReactNode;
  className?: string;
  state: ToolState<Output>;
}

/** Shows the answer of a tool. While a newer one is loading, the old one stays and fades. */
export function Loaded<Output>({
  children,
  className,
  state,
}: LoadedProps<Output>) {
  if (state.error) {
    return <ErrorNote message={state.error} onRetry={state.reload} />;
  }
  if (!state.data) {
    return (
      <p className="py-2 text-muted-foreground text-sm" role="status">
        Loading …
      </p>
    );
  }
  return (
    <div
      aria-busy={state.loading}
      className={cn(
        "transition-opacity delay-150",
        state.loading && "opacity-60",
        className
      )}
    >
      {children(state.data)}
    </div>
  );
}
