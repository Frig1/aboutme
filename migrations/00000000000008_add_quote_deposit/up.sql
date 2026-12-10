ALTER TABLE quotes ADD COLUMN deposit_percent INTEGER CHECK (deposit_percent BETWEEN 1 AND 100);
ALTER TABLE quotes ADD COLUMN deposit_cents BIGINT CHECK (deposit_cents IS NULL OR (deposit_cents > 0 AND deposit_percent IS NULL));
