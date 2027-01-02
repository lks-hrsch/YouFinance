import type { ReactNode } from "react";

interface PageHeaderProps {
  /** Controls that apply to the whole page */
  children?: ReactNode;
  description?: ReactNode;
  title: string;
}

export default function PageHeader({
  children,
  description,
  title,
}: PageHeaderProps) {
  return (
    <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
      <div>
        <h1 className="font-semibold text-2xl tracking-tight">{title}</h1>
        {description && (
          <p className="text-muted-foreground text-sm">{description}</p>
        )}
      </div>
      {children && (
        <div className="flex flex-wrap items-center gap-2">{children}</div>
      )}
    </div>
  );
}
