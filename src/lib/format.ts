import type { Day, Money, Month } from "@/models/typeshare_definitions";

const NOT_ZERO = /[1-9]/;
const MINUS = "\u2212";
const SPACE = "\u00a0";
export const NOTHING = "–";

const cents = new Intl.NumberFormat("en-US", {
  maximumFractionDigits: 2,
  minimumFractionDigits: 2,
});
const whole = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });
const compact = new Intl.NumberFormat("en-US", {
  maximumFractionDigits: 1,
  notation: "compact",
});
// crypto is traded in hundred millionths
const quantity = new Intl.NumberFormat("en-US", { maximumFractionDigits: 8 });

function signed(value: number, text: string) {
  return value < 0 && NOT_ZERO.test(text) ? MINUS + text : text;
}

function unit(
  value: number | undefined,
  format: (absolute: number) => string,
  suffix: string
) {
  if (value === undefined || value === null) {
    return NOTHING;
  }
  return signed(value, format(Math.abs(value))) + SPACE + suffix;
}

/** 1,234.56 € */
export function euro(value?: Money): string {
  return unit(value, cents.format, "€");
}

/** 1,234.56 €, or 1,234.56 USD: a transaction keeps the currency of its bank */
export function money(value: Money | undefined, currency = "EUR"): string {
  return unit(value, cents.format, currency === "EUR" ? "€" : currency);
}

/** 1,235 €, where the cents do not matter */
export function roundEuro(value?: Money): string {
  return unit(value, whole.format, "€");
}

/** For axes: 1,500 below ten thousand, 20K above */
export function axisNumber(value: number, largest: number): string {
  const format = largest >= 10_000 ? compact : whole;
  return signed(value, format.format(Math.abs(value)));
}

/** 0.125 becomes 12.5 % */
export function percent(value?: number, digits = 1): string {
  return unit(
    value === undefined || value === null ? undefined : value * 100,
    (absolute) =>
      absolute.toLocaleString("en-US", { maximumFractionDigits: digits }),
    "%"
  );
}

/** For columns of percentages: always with the same number of decimals */
export function share(value: number, digits = 1): string {
  return unit(value * 100, (absolute) => absolute.toFixed(digits), "%");
}

export function plain(value?: number): string {
  return value === undefined || value === null
    ? NOTHING
    : signed(value, quantity.format(Math.abs(value)));
}

export function months(value?: number): string {
  return unit(
    value,
    (absolute) =>
      absolute.toLocaleString("en-US", { maximumFractionDigits: 1 }),
    value === 1 ? "month" : "months"
  );
}

const MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];
const LONG_MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];

/** 1 = Jan */
export function monthName(month: number): string {
  return MONTHS[month - 1] ?? NOTHING;
}

/** 2027-02 becomes February 2027 */
export function longMonth(month?: Month): string {
  if (!month) {
    return NOTHING;
  }
  const [year, number] = month.split("-").map(Number);
  return `${LONG_MONTHS[number - 1]} ${year}`;
}

/** 2027-02 becomes Feb 2027 */
export function shortMonth(month?: Month): string {
  if (!month) {
    return NOTHING;
  }
  const [year, number] = month.split("-").map(Number);
  return `${monthName(number)} ${year}`;
}

/** 2027-02-03 becomes 3 Feb 2027, without the year if it is the given one */
export function date(day?: Day, withoutYear?: number): string {
  if (!day) {
    return NOTHING;
  }
  const [year, month, number] = day.split("-").map(Number);
  const short = `${number} ${monthName(month)}`;
  return year === withoutYear ? short : `${short} ${year}`;
}

const ISO_DAY = /\b\d{4}-\d{2}-\d{2}\b/g;
/** Names of arguments at the end of a question, such as "(payee, or due_date)" */
const ARGUMENTS = / \([^()]*\b(payee|debit|[a-z]+_[a-z_]+)\b[^()]*\)$/;

/** A sentence of a tool as a person reads it: with written dates and without the names of arguments. */
export function sentence(text: string): string {
  return text.replace(ARGUMENTS, "").replace(ISO_DAY, (day) => date(day));
}

const ordinals = new Intl.PluralRules("en-US", { type: "ordinal" });
const ENDINGS: Partial<Record<Intl.LDMLPluralRule, string>> = {
  few: "rd",
  one: "st",
  two: "nd",
};

/** 2 becomes 2nd */
export function ordinal(value: number): string {
  return value + (ENDINGS[ordinals.select(value)] ?? "th");
}

function pad(value: number) {
  return String(value).padStart(2, "0");
}

export function today(): Day {
  const now = new Date();
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

export function addMonths(month: Month, count: number): Month {
  const [year, number] = month.split("-").map(Number);
  const index = year * 12 + number - 1 + count;
  return `${Math.floor(index / 12)}-${pad((index % 12) + 1)}`;
}

export function lastDayOfMonth(month: Month): Day {
  const [year, number] = month.split("-").map(Number);
  return `${month}-${pad(new Date(year, number, 0).getDate())}`;
}

/** An amount as it stands in an input field: 1,234.50 */
export function amountText(value: Money): string {
  return (value < 0 ? "-" : "") + cents.format(Math.abs(value));
}

const GROUPED = /^\d{1,3}([.,]\d{3})+$/;

/**
 * Reads an amount the way people type it: 1234.5, 1,234.50, 1.234,50 or 12,5. The last separator is the decimal one,
 * unless exactly three digits follow it.
 */
export function parseAmount(text: string): number | undefined {
  const bare = text.replace(/[\s€]/g, "").replace(MINUS, "-");
  const negative = bare.startsWith("-");
  const digits = negative ? bare.slice(1) : bare;
  const last = Math.max(digits.lastIndexOf("."), digits.lastIndexOf(","));
  const normal =
    last < 0 || GROUPED.test(digits)
      ? digits.replace(/[.,]/g, "")
      : `${digits.slice(0, last).replace(/[.,]/g, "")}.${digits.slice(last + 1)}`;
  return parseNumber(negative ? `-${normal}` : normal);
}

/** Reads a plain number with a decimal point or comma. */
export function parseNumber(text: string): number | undefined {
  const normal = text.trim().replace(",", ".");
  const value = Number(normal);
  return normal === "" || Number.isNaN(value) ? undefined : value;
}
