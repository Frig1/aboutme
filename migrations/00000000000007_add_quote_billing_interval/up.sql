ALTER TABLE quote_sections ADD COLUMN billing_months INTEGER CHECK (
    billing_months IS NULL OR (
        typeof(billing_months) = 'integer' AND billing_months BETWEEN 1 AND 2147483647
    )
);
