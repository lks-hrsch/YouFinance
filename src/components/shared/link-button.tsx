import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

interface LinkButtonProps {
  children: ReactNode;
  className?: string;
  onClick: () => void;
  title?: string;
}

/** A name in a list that opens its entry. */
export default function LinkButton({ className, ...props }: LinkButtonProps) {
  return (
    <button
      className={cn(
        "rounded-sm text-left underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring",
        className
      )}
      type="button"
      {...props}
    />
  );
}
