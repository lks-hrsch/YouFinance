import Meter from "@/components/shared/meter";
import { euro } from "@/lib/format";
import type { TaxesView } from "@/models/typeshare_definitions";

/** What is left of the saver's allowance this year, over all banks. */
export default function TaxSummary({ taxes }: { taxes: TaxesView }) {
  return (
    <div className="space-y-1.5">
      <p>
        <span className="font-semibold text-2xl">{euro(taxes.left)}</span>{" "}
        <span className="text-muted-foreground text-sm">
          left in {taxes.year}
        </span>
      </p>
      <Meter
        label={`Saver's allowance ${taxes.year}: used`}
        value={taxes.limit > 0 ? taxes.used / taxes.limit : 0}
      />
      <p className="text-muted-foreground text-xs tabular-nums">
        {euro(taxes.used)} of {euro(taxes.limit)} used
        {taxes.granted !== taxes.limit &&
          `, ${euro(taxes.granted)} granted to banks`}
      </p>
    </div>
  );
}
