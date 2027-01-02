"use client";

import { type FormEvent, type ReactNode, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { errorText } from "@/lib/tools";
import { cn } from "@/lib/utils";
import { ErrorNote } from "./states";

interface FormDialogProps {
  /** false: there is nothing left to cancel */
  cancel?: boolean;
  children?: ReactNode;
  className?: string;
  description?: ReactNode;
  /** Buttons at the left of the footer, e.g. to delete */
  extra?: ReactNode;
  onClose: () => void;
  /** Closes the dialog when done, unless it returns false. Throws what went wrong. */
  onSubmit: () => Promise<unknown>;
  submit: string;
  title: string;
  variant?: "default" | "destructive";
}

export default function FormDialog({
  cancel = true,
  children,
  className,
  description,
  extra,
  onClose,
  onSubmit,
  submit,
  title,
  variant = "default",
}: FormDialogProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    // a dialog opened from this one is its child in React
    event.stopPropagation();
    setBusy(true);
    setError(undefined);
    try {
      if ((await onSubmit()) !== false) {
        onClose();
      }
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog onOpenChange={(open) => !open && onClose()} open>
      <DialogContent
        className={cn(
          "flex max-h-[calc(100vh-2rem)] flex-col gap-0 p-0",
          className
        )}
        {...(description ? {} : { "aria-describedby": undefined })}
      >
        <DialogHeader className="border-b px-5 py-4 pr-12">
          <DialogTitle>{title}</DialogTitle>
          {description && <DialogDescription>{description}</DialogDescription>}
        </DialogHeader>
        <form className="flex min-h-0 flex-col" onSubmit={handleSubmit}>
          <div className="min-h-0 space-y-4 overflow-y-auto px-5 py-4 empty:hidden">
            {children}
            {error && <ErrorNote message={error} />}
          </div>
          <DialogFooter className="border-t px-5 py-3 sm:items-center">
            {extra && <div className="sm:mr-auto">{extra}</div>}
            {cancel && (
              <Button onClick={onClose} type="button" variant="outline">
                Cancel
              </Button>
            )}
            <Button disabled={busy} type="submit" variant={variant}>
              {busy ? "Saving …" : submit}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
