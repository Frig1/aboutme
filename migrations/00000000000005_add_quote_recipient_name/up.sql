ALTER TABLE quotes ADD COLUMN recipient_name TEXT CHECK (
    recipient_name IS NULL OR length(trim(recipient_name)) BETWEEN 1 AND 120
);
