ALTER TABLE quotes RENAME COLUMN deposit_rounding TO previous_deposit_rounding;
ALTER TABLE quotes ADD COLUMN deposit_rounding INTEGER CHECK (deposit_rounding IN (1, 5, 10, 50, 100, 1000));
UPDATE quotes SET deposit_rounding = previous_deposit_rounding WHERE previous_deposit_rounding IS NOT NULL;
ALTER TABLE quotes DROP COLUMN previous_deposit_rounding;
