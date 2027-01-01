"use client";

import { type FormEvent, type ReactNode, useState } from "react";
import {
  AmountField,
  CheckField,
  ChoiceField,
  NumberField,
  PercentField,
  TextField,
} from "@/components/shared/fields";
import Panel from "@/components/shared/panel";
import { ErrorNote } from "@/components/shared/states";
import Status from "@/components/shared/status";
import { Button } from "@/components/ui/button";
import { changes } from "@/lib/changes";
import { callTool, errorText, sameName } from "@/lib/tools";
import type { Settings } from "@/models/typeshare_definitions";

interface SettingsFormProps {
  accounts: string[];
  pots: string[];
  settings: Settings;
}

/** Ages as typed: "55, 60, 67" */
function numbers(text = ""): number[] {
  return (text.match(/\d+/g) ?? []).map(Number);
}

function lines(text = ""): string[] {
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
}

export default function SettingsForm({
  accounts,
  pots,
  settings,
}: SettingsFormProps) {
  const [draft, setDraft] = useState<Partial<Settings>>(settings);
  const [ages, setAges] = useState<string | undefined>(
    settings.coast_ages.join(", ")
  );
  const [rules, setRules] = useState<string | undefined>(
    settings.rules.join("\n")
  );
  const [error, setError] = useState<string>();
  const set = (change: Partial<Settings>) =>
    setDraft((previous) => ({ ...previous, ...change }));

  const changed = changes(settings, {
    ...draft,
    coast_ages: numbers(ages),
    rules: lines(rules),
  });
  const isChanged = Object.keys(changed).length > 0;

  const save = async (event: FormEvent) => {
    event.preventDefault();
    setError(undefined);
    try {
      await callTool("set_settings", changed);
    } catch (failure) {
      setError(errorText(failure));
    }
  };

  const reservePots = draft.reserve_pots ?? [];
  const isReserve = (pot: string) =>
    reservePots.some((other) => sameName(other, pot));
  const togglePot = (pot: string, chosen: boolean) =>
    set({
      reserve_pots: chosen
        ? [...reservePots, pot]
        : reservePots.filter((other) => !sameName(other, pot)),
    });
  // also if it is hidden now, otherwise it would look as if none was chosen
  const chosenAccounts = [
    ...new Set([...accounts, settings.reserve_account].filter(Boolean)),
  ];
  // still in the settings, so they have to be shown to get rid of them
  const lostPots = settings.reserve_pots.filter(
    (name) => !pots.some((pot) => sameName(pot, name))
  );

  return (
    <form className="grid gap-4" onSubmit={save}>
      <Group
        description="For the years ahead. All amounts are in today's money."
        title="Assumptions"
      >
        <PercentField
          hint="Share of the portfolio I can spend per year"
          label="Withdrawal rate"
          onChange={(withdrawal_rate) => set({ withdrawal_rate })}
          required
          value={draft.withdrawal_rate}
        />
        <PercentField
          hint="Per year, after inflation"
          label="Return"
          min={-100}
          onChange={(real_return) => set({ real_return })}
          required
          value={draft.real_return}
        />
        <PercentField
          hint="Including solidarity surcharge"
          label="Capital gains tax"
          onChange={(capital_gains_tax) => set({ capital_gains_tax })}
          required
          value={draft.capital_gains_tax}
        />
        <NumberField
          hint="For the age at retirement"
          label="Year of birth"
          min={1900}
          onChange={(birth_year) => set({ birth_year })}
          value={draft.birth_year}
        />
        <AmountField
          label="Portfolio wanted at retirement"
          min={0}
          onChange={(coast_target) => set({ coast_target })}
          value={draft.coast_target}
        />
        <TextField
          hint="Separated by commas"
          label="Retirement ages to compare"
          onChange={setAges}
          value={ages}
        />
      </Group>

      <Group
        description="Empty: no target or no limit"
        title="Targets and limits"
      >
        <PercentField
          hint="Share of net income"
          label="Saving rate"
          onChange={(saving_rate_target) => set({ saving_rate_target })}
          value={draft.saving_rate_target}
        />
        <NumberField
          hint="Months of basic costs"
          label="Emergency fund"
          min={0}
          onChange={(emergency_fund_target_months) =>
            set({ emergency_fund_target_months })
          }
          value={draft.emergency_fund_target_months}
        />
        <AmountField
          hint="Per year, over all banks"
          label="Saver's allowance"
          min={0}
          onChange={(tax_allowance_limit) => set({ tax_allowance_limit })}
          required
          value={draft.tax_allowance_limit}
        />
        <PercentField
          hint="At most this share of net worth"
          label="Things that lose value"
          onChange={(consumer_goods_max_share) =>
            set({ consumer_goods_max_share })
          }
          value={draft.consumer_goods_max_share}
        />
        <PercentField
          hint="At most this share of net worth"
          label="Cars"
          onChange={(cars_max_share) => set({ cars_max_share })}
          value={draft.cars_max_share}
        />
        <PercentField
          hint="At most this share of yearly net income"
          label="Loss of value per year"
          onChange={(yearly_loss_max_share) => set({ yearly_loss_max_share })}
          value={draft.yearly_loss_max_share}
        />
      </Group>

      <Group
        description="Needed to work out how much has to be on it today"
        title="Payday and bills account"
      >
        <NumberField
          hint="Day of the month on which the pots are filled"
          label="Payday transfers on day"
          min={1}
          onChange={(refill_day) => set({ refill_day })}
          value={draft.refill_day}
        />
        <ChoiceField
          hint="Yearly and quarterly bills are paid from it"
          label="Bills account"
          none="Not chosen"
          onChange={(reserve_account) => set({ reserve_account })}
          options={chosenAccounts.map((account) => ({
            label: account,
            value: account,
          }))}
          value={draft.reserve_account}
        />
        <fieldset className="space-y-2">
          <legend className="mb-1.5 font-medium text-[13px] leading-none">
            Pots on this account
          </legend>
          {pots.length + lostPots.length === 0 && (
            <p className="text-muted-foreground text-xs">No pots yet.</p>
          )}
          {pots.map((pot) => (
            <CheckField
              key={pot}
              label={pot}
              onChange={(chosen) => togglePot(pot, chosen)}
              value={isReserve(pot)}
            />
          ))}
          {lostPots.map((pot) => (
            <CheckField
              hint="There is no such pot any more"
              key={pot}
              label={pot}
              onChange={(chosen) => togglePot(pot, chosen)}
              value={isReserve(pot)}
            />
          ))}
        </fieldset>
      </Group>

      <Panel description="One per line, shown with the goals" title="My rules">
        <TextField label="Rules" multiline onChange={setRules} value={rules} />
      </Panel>

      {error && <ErrorNote message={error} />}
      {isChanged && (
        <div className="sticky bottom-4 flex items-center justify-between gap-3 rounded-lg border bg-card px-4 py-3 shadow-lg">
          <Status className="text-sm" state="info">
            Your changes are not saved yet
          </Status>
          <Button type="submit">Save settings</Button>
        </div>
      )}
    </form>
  );
}

function Group({
  children,
  description,
  title,
}: {
  children: ReactNode;
  description: string;
  title: string;
}) {
  return (
    <Panel description={description} title={title}>
      <div className="grid gap-4 pt-1 sm:grid-cols-2 lg:grid-cols-3">
        {children}
      </div>
    </Panel>
  );
}
