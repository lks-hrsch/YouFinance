import FormDialog from "./form-dialog";
import { ErrorNote } from "./states";

interface ErrorDialogProps {
  message: string;
  onClose: () => void;
  title: string;
}

/** Says why a dialog cannot be shown. */
export default function ErrorDialog({
  message,
  onClose,
  title,
}: ErrorDialogProps) {
  return (
    <FormDialog
      cancel={false}
      className="sm:max-w-md"
      onClose={onClose}
      onSubmit={() => Promise.resolve()}
      submit="Close"
      title={title}
    >
      <ErrorNote message={message} />
    </FormDialog>
  );
}
