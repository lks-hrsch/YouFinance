-- What is known about a budget item or a transaction so that the two find each other.

ALTER TABLE budget_items ADD COLUMN payee TEXT; -- text that identifies the transactions of the item

-- What the user says about a transaction. A table of its own, without a foreign key: `transactions` is rebuilt by some
-- migrations, and dropping the old table would take columns and dependent rows with it. The ids stay the same.
CREATE TABLE transaction_details (
    transaction_id  INTEGER PRIMARY KEY NOT NULL,
    own_transfer    BOOLEAN NOT NULL -- between own accounts; wins over what the transactions suggest
);
