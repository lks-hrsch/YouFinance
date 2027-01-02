# portfolio breakdown

The system shall show how much money sits in every single company, to the cent: what is held directly plus what is held
through funds and ETFs. The same money can be grouped by country, sector, asset class or fund.

```text
Apple Inc                     3,589.94
  held directly               1,611.60
  Demo World Index Fund       1,389.87   9.5 % of the fund
  Demo Technology Fund          588.47  18.5 % of the fund
```

![Breakdown by company with made-up data](../images/portfolio.webp)

## Getting the Holdings of a Fund

Fund issuers publish what a fund consists of. Download the file from the product page of the fund:

| Issuer    | Where                    | File                |
| --------- | ------------------------ | ------------------- |
| iShares   | "Download holdings"      | `.xls` (really XML) |
| SPDR      | daily holdings           | `.xlsx`             |
| Xtrackers | constituents             | `.xlsx`             |
| Amundi    | "Komponenten des ETFs"   | `.xlsx`             |
| Invesco   | holdings, "show all", then "export data" | `.xlsx` |

Any other CSV, TSV or `.xlsx` file works as well if it has a table with names and weights. Save old Excel files (a real
`.xls`) as `.xlsx` first.

- The format is recognised by the content of the file, not by its name.
- Column titles may be German or English. Name and weight are required; ISIN, ticker, country, sector and asset class
  are used if they are there.
- Weights may be percentages or fractions, with a decimal comma or point.
- If the file also lists the market value of each holding, the weights are calculated from these values, because published
  weights are often rounded to 0.01 %. This is only done for complete lists in a single currency, and only if the values
  fit the published weights. If they do not, the published weights are used and the import says so.
- Rows that add up others, e.g. "Total Net Assets" or "Gesamtsumme", are left out. So is a row without ISIN and ticker
  that alone is the whole fund although the others already are; the import then names it. If the weights still add up to
  more than 150 %, the file is refused.
- Files above 50 MB, or with far more cells than any list of holdings has, are refused.
- If a fund publishes no usable file, the holdings of another fund on the **same index** are a good substitute. Say so
  in the source, e.g. `holdings of Example World ETF, same index`. It is shown next to the fund.

## Importing

- **App**: in the portfolio, choose "Import holdings" next to the fund and select the file.
- **Agent**: call `import_fund_holdings` with `isin` and `path` (or `content_base64`), if needed with `as_of` and
  `source`.

The fund must be known, so record a position of it first. Importing again replaces the earlier holdings. The answer
contains warnings, e.g. if the file lists only the ten largest holdings, has no date or belongs to another fund.

[`demo-fund-holdings.csv`](../examples/demo-fund-holdings.csv) shows the simplest layout. It belongs to the fund
`LU00DEM0EMK5` of the [demo plan](../examples/demo-plan.json).

## What is Shown

- **Nothing is hidden**: what the holdings of a fund do not explain is a row of its own, "Other holdings of ...", or
  "... (holdings not imported)" if there are none. Both are marked as unresolved.
- **Exact cents**: all rows add up to the total, and the sources of a row add up to the row. Each fund is rounded down
  per holding, then the missing cents go to the holdings that lost most. Companies worth less than half a cent usually
  end up with nothing and are left out.
- Weights that add up to more than 100 % because of rounding are scaled down.
- Cash, futures and the like inside funds are one row, "Cash and derivatives in funds". It can be negative.
- Gold, crypto, bonds and money market funds are rows as they are.
- Positions in shared accounts are not counted.

## When Two Lines are the Same Company

1. The same ISIN is the same company.
2. Share classes are one company, e.g. Alphabet A and C. Each stays visible as a source. Two ISINs are never joined only
   because their names are similar: US shares must have the same issuer number, others must be marked as a class or a
   depositary receipt.
3. Lines without ISIN (the iShares `.xls` has none) are matched by name, without legal form, share class and par value. If a
   name fits several companies, ticker and sector decide; if they do not help either, the line stays alone. A long name
   that was cut off within a word ("Taiwan Semiconductor Manufac") matches the complete one.

So a company may rarely appear twice, e.g. as "GSK" and "GlaxoSmithKline", but two companies should not be mixed up.
Country and sector of a company come from whichever fund states them.

## Limits

- The result is as precise as the file. With market values, as in the `.xls` of iShares, a company is right to the cent
  on the day of the holdings. With weights rounded to 0.01 % only, a company can be off by about 1 in a position of
  10,000, and the smallest ones, listed with 0.00 %, are left out.
- Futures count with their published weight if the file lists what they stand for instead of what they are worth.
- Holdings and prices are from different days. The date of the holdings is shown for each fund. Xtrackers files only
  name a day on their sheet, which may be the day of the download.
- Funds of funds are broken down one level only.
- Synthetic ETFs do not own the shares of their index. Import the holdings of a fund on the same index to see what they
  follow, or leave them unresolved.
