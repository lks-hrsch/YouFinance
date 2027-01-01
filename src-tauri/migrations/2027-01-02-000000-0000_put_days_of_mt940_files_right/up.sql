-- MT940 files begin a transaction with the value date, and the booking day follows without a year. The value date was
-- stored as the booking day, and the booking day as the value date, with the year of the other one. A sync reads the files
-- again every time, so it would add these transactions a second time. Only those that are surely from such a file.
CREATE TEMP TABLE mt940_days AS
SELECT
    id,
    CASE
        WHEN julianday(value_date) - julianday(booking_date) > 183 THEN date(value_date, '-1 year')
        WHEN julianday(value_date) - julianday(booking_date) < -183 THEN date(value_date, '+1 year')
        ELSE value_date
    END AS booking_date,
    -- 30 February is a value date in some files, but no day
    CASE WHEN date(booking_date) = booking_date THEN booking_date END AS value_date
FROM transactions
WHERE value_date <> booking_date
    AND date(value_date) IS NOT NULL
    AND id IN (
        SELECT link.transaction_id
        FROM transaction_providers AS link
        JOIN providers ON providers.id = link.provider_id
        GROUP BY link.transaction_id
        HAVING min(providers.name) = 'LocalMTA' AND max(providers.name) = 'LocalMTA'
    );

-- First out of the way, because one can get the day another one still has.
UPDATE transactions SET booking_date = 'MT940 ' || id WHERE id IN (SELECT id FROM mt940_days);

UPDATE OR IGNORE transactions
SET (booking_date, value_date) =
    (SELECT days.booking_date, days.value_date FROM mt940_days AS days WHERE days.id = transactions.id)
WHERE id IN (SELECT id FROM mt940_days);

-- Two equal payments that are now on the same day: the second one without the account itself, as the import does it.
UPDATE transactions
SET debtor_iban = NULL,
    (booking_date, value_date) =
    (SELECT days.booking_date, days.value_date FROM mt940_days AS days WHERE days.id = transactions.id)
WHERE booking_date = 'MT940 ' || id;

DROP TABLE mt940_days;
