CREATE TEMP TABLE quote_billing_rollback_guard (
    has_recurring_prices INTEGER NOT NULL
        CONSTRAINT recurring_prices_must_be_removed_before_rollback CHECK (has_recurring_prices = 0)
);

INSERT INTO quote_billing_rollback_guard
SELECT EXISTS (SELECT 1 FROM quote_sections WHERE billing_months IS NOT NULL);

DROP TABLE quote_billing_rollback_guard;
ALTER TABLE quote_sections DROP COLUMN billing_months;
