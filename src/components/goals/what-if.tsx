"use client";

import { RotateCcw } from "lucide-react";
import { useDeferredValue, useId, useState } from "react";
import LineChart from "@/components/shared/line-chart";
import Panel from "@/components/shared/panel";
import { Loaded } from "@/components/shared/states";
import Status from "@/components/shared/status";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  amountText,
  euro,
  parseAmount,
  percent,
  roundEuro,
  shortMonth,
} from "@/lib/format";
import { useTool } from "@/lib/tools";
import type {
  ForecastTarget,
  ForecastView,
} from "@/models/typeshare_definitions";

const STEP = 10;

/** Move the monthly saving and see when the milestones are reached. */
export default function WhatIf() {
  const plan = useTool("forecast", {});
  return (
    <Panel
      description="Returns are an assumption, not a promise. All savings count as invested, in today's money."
      title="What if I saved a different amount?"
    >
      <Loaded state={plan}>
        {(data) => <Forecast key={data.planned_monthly_saving} plan={data} />}
      </Loaded>
    </Panel>
  );
}

function Forecast({ plan }: { plan: ForecastView }) {
  const planned = plan.planned_monthly_saving;
  const [saving, setSaving] = useState(planned);
  const forecast = useTool("forecast", {
    monthly_saving: useDeferredValue(saving),
  });
  return (
    <div className="space-y-4">
      <SavingControl
        most={Math.max(planned + plan.left, planned * 2, 500)}
        onChange={setSaving}
        planned={planned}
        value={saving}
      />
      <Loaded state={forecast}>
        {(data) => (
          <div className="grid gap-6 xl:grid-cols-[minmax(0,1fr)_26rem]">
            <LineChart
              height={260}
              lines={[
                {
                  area: true,
                  color: "var(--chart-1)",
                  label: `Portfolio with ${euro(data.monthly_saving)} a month`,
                  values: data.points.map((point) => point.portfolio),
                },
                {
                  color: "var(--chart-2)",
                  label: "As planned",
                  values: data.points.map(
                    (point) => point.portfolio_as_planned
                  ),
                },
              ]}
              months={data.points.map((point) => point.month)}
              title="Portfolio over the years"
            />
            <div className="space-y-4">
              <p className="text-sm">
                <LeftOver forecast={data} />
              </p>
              <Targets targets={data.targets} />
            </div>
          </div>
        )}
      </Loaded>
    </div>
  );
}

function LeftOver({ forecast }: { forecast: ForecastView }) {
  const rate =
    forecast.saving_rate !== undefined &&
    `${percent(forecast.saving_rate)} of income`;
  return forecast.left < 0 ? (
    <Status state="bad">
      {euro(-forecast.left)} a month more than the budget allows
      {rate && `, ${rate}`}
    </Status>
  ) : (
    <Status state="good">
      {euro(forecast.left)} a month stay free{rate && `, saving ${rate}`}
    </Status>
  );
}

function SavingControl({
  most,
  onChange,
  planned,
  value,
}: {
  most: number;
  onChange: (value: number) => void;
  planned: number;
  value: number;
}) {
  const id = useId();
  const [text, setText] = useState(amountText(value));
  const set = (saving: number) => {
    onChange(saving);
    setText(amountText(saving));
  };
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
      <Label htmlFor={id}>Saving per month</Label>
      <input
        aria-label="Saving per month"
        className="min-w-40 flex-1 accent-chart-1"
        max={Math.ceil(most / STEP) * STEP}
        min={0}
        onChange={(event) => set(Number(event.target.value))}
        step={STEP}
        type="range"
        value={value}
      />
      <div className="relative w-32">
        <Input
          aria-invalid={parseAmount(text) === undefined}
          className="pr-8 text-right tabular-nums"
          id={id}
          inputMode="decimal"
          onChange={(event) => {
            setText(event.target.value);
            const amount = parseAmount(event.target.value);
            if (amount >= 0) {
              onChange(amount);
            }
          }}
          value={text}
        />
        <span
          aria-hidden
          className="pointer-events-none absolute inset-y-0 right-3 flex items-center text-muted-foreground text-sm"
        >
          €
        </span>
      </div>
      <Button
        disabled={value === planned}
        onClick={() => set(planned)}
        size="sm"
        variant="ghost"
      >
        <RotateCcw aria-hidden />
        As planned
      </Button>
    </div>
  );
}

function Targets({ targets }: { targets: ForecastTarget[] }) {
  if (targets.length === 0) {
    return (
      <p className="text-muted-foreground text-sm">
        Add milestones to see when they are reached.
      </p>
    );
  }
  return (
    <table className="w-full text-[13px]">
      <thead className="text-muted-foreground text-xs">
        <tr>
          <th className="pb-1 text-left font-medium" scope="col">
            Reached
          </th>
          <th className="pb-1 text-right font-medium" scope="col">
            With this
          </th>
          <th className="pb-1 text-right font-medium" scope="col">
            As planned
          </th>
        </tr>
      </thead>
      <tbody>
        {targets.map((target) => (
          <tr className="border-t" key={`${target.label} ${target.target}`}>
            <td className="py-1.5 pr-2">
              {target.label}
              <span className="block text-muted-foreground text-xs">
                {roundEuro(target.target)}
              </span>
            </td>
            <td className="whitespace-nowrap py-1.5 pl-2 text-right align-top font-semibold">
              {when(target.reached)}
            </td>
            <td className="whitespace-nowrap py-1.5 pl-3 text-right align-top text-muted-foreground">
              {when(target.reached_as_planned)}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function when(month?: string) {
  return month ? shortMonth(month) : "not in 60 years";
}
