"use client";

import { type ReactNode, useId, useState } from "react";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { NativeSelect } from "@/components/ui/native-select";
import { Textarea } from "@/components/ui/textarea";
import { amountText, parseAmount, parseNumber } from "@/lib/format";
import { cn } from "@/lib/utils";
import type { Day } from "@/models/typeshare_definitions";

interface FieldProps {
  className?: string;
  hint?: ReactNode;
  label: string;
}

interface ValueProps<Value> extends FieldProps {
  onChange: (value?: Value) => void;
  required?: boolean;
  value?: Value;
}

function Field({
  children,
  className,
  hint,
  id,
  label,
}: FieldProps & { children: ReactNode; id: string }) {
  return (
    <div className={cn("min-w-0 space-y-1.5", className)}>
      <Label className="text-[13px]" htmlFor={id}>
        {label}
      </Label>
      {children}
      {hint && (
        <p className="text-muted-foreground text-xs" id={`${id}-hint`}>
          {hint}
        </p>
      )}
    </div>
  );
}

interface TextFieldProps extends ValueProps<string> {
  multiline?: boolean;
  placeholder?: string;
  /** Values used before, offered while typing */
  suggestions?: string[];
}

export function TextField({
  multiline = false,
  onChange,
  placeholder,
  required,
  suggestions,
  value,
  ...field
}: TextFieldProps) {
  const id = useId();
  const control = {
    "aria-describedby": field.hint ? `${id}-hint` : undefined,
    id,
    placeholder,
    required,
    value: value ?? "",
  };
  return (
    <Field id={id} {...field}>
      {multiline ? (
        <Textarea
          {...control}
          onChange={(event) => onChange(event.target.value || undefined)}
        />
      ) : (
        <Input
          {...control}
          autoComplete="off"
          list={suggestions ? `${id}-list` : undefined}
          onChange={(event) => onChange(event.target.value || undefined)}
        />
      )}
      {suggestions && (
        <datalist id={`${id}-list`}>
          {suggestions.map((suggestion) => (
            <option key={suggestion} value={suggestion} />
          ))}
        </datalist>
      )}
    </Field>
  );
}

interface NumericFieldProps extends ValueProps<number> {
  format: (value: number) => string;
  min?: number;
  parse: (text: string) => number | undefined;
  unit?: string;
}

function NumericField({
  format,
  min,
  onChange,
  parse,
  required,
  unit,
  value,
  ...field
}: NumericFieldProps) {
  const id = useId();
  const [text, setText] = useState(value === undefined ? "" : format(value));

  const change = (input: HTMLInputElement) => {
    const parsed = parse(input.value);
    const empty = input.value.trim() === "";
    let problem = "";
    if (!empty && parsed === undefined) {
      problem = "Enter a number, e.g. 12.50";
    } else if (parsed < min) {
      problem = `At least ${min}`;
    }
    // the browser then refuses to submit the form and says why
    input.setCustomValidity(problem);
    setText(input.value);
    onChange(parsed);
  };

  return (
    <Field id={id} {...field}>
      <div className="relative">
        <Input
          aria-describedby={field.hint ? `${id}-hint` : undefined}
          autoComplete="off"
          className={cn("text-right tabular-nums", unit && "pr-8")}
          id={id}
          inputMode="decimal"
          onChange={(event) => change(event.target)}
          required={required}
          value={text}
        />
        {unit && (
          <span
            aria-hidden
            className="pointer-events-none absolute inset-y-0 right-3 flex items-center text-muted-foreground text-sm"
          >
            {unit}
          </span>
        )}
      </div>
    </Field>
  );
}

type NumberProps = ValueProps<number> & { min?: number };

export function AmountField(props: NumberProps) {
  return (
    <NumericField {...props} format={amountText} parse={parseAmount} unit="€" />
  );
}

/** Shows 4 %, hands out 0.04. */
export function PercentField({ min = 0, ...props }: NumberProps) {
  return (
    <NumericField
      {...props}
      format={(value) => String(Number((value * 100).toFixed(4)))}
      min={min}
      parse={(text) => {
        const value = parseNumber(text);
        return value === undefined
          ? undefined
          : Number((value / 100).toFixed(6));
      }}
      unit="%"
    />
  );
}

export function NumberField(props: NumberProps & { unit?: string }) {
  return <NumericField {...props} format={String} parse={parseNumber} />;
}

export function DateField({
  onChange,
  required,
  value,
  ...field
}: ValueProps<Day>) {
  const id = useId();
  return (
    <Field id={id} {...field}>
      <Input
        aria-describedby={field.hint ? `${id}-hint` : undefined}
        id={id}
        onChange={(event) => onChange(event.target.value || undefined)}
        required={required}
        type="date"
        value={value ?? ""}
      />
    </Field>
  );
}

interface ChoiceFieldProps<Value> extends ValueProps<Value> {
  /** Text for no choice; leave out if something has to be chosen */
  none?: string;
  options: { label: string; value: Value }[];
}

export function ChoiceField<Value extends string | number>({
  none,
  onChange,
  options,
  required,
  value,
  ...field
}: ChoiceFieldProps<Value>) {
  const id = useId();
  return (
    <Field id={id} {...field}>
      <NativeSelect
        aria-describedby={field.hint ? `${id}-hint` : undefined}
        id={id}
        onChange={(event) =>
          onChange(
            options.find(
              (option) => String(option.value) === event.target.value
            )?.value
          )
        }
        required={required}
        value={value ?? ""}
      >
        {none !== undefined && <option value="">{none}</option>}
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </NativeSelect>
    </Field>
  );
}

export function CheckField({
  className,
  hint,
  label,
  onChange,
  value = false,
}: FieldProps & { onChange: (value: boolean) => void; value?: boolean }) {
  const id = useId();
  return (
    <div className={cn("flex items-start gap-2", className)}>
      <Checkbox
        checked={value}
        className="mt-0.5"
        id={id}
        onCheckedChange={(checked) => onChange(checked === true)}
      />
      <div className="space-y-0.5">
        <Label className="text-[13px] leading-5" htmlFor={id}>
          {label}
        </Label>
        {hint && <p className="text-muted-foreground text-xs">{hint}</p>}
      </div>
    </div>
  );
}
