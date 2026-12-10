ALTER TABLE quotes ADD COLUMN deposit_rounding INTEGER CHECK (deposit_rounding IN (1, 5, 10, 50, 100));
