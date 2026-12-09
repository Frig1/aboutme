DROP INDEX quote_sections_quote_position;
ALTER TABLE quote_sections RENAME TO quote_sections_previous;

CREATE TABLE quote_sections (
    id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
    quote_id TEXT NOT NULL REFERENCES quotes(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    description TEXT NOT NULL CHECK (length(trim(description)) > 0),
    estimate_min_minutes INTEGER NOT NULL CHECK (estimate_min_minutes >= 0),
    estimate_max_minutes INTEGER CHECK (
        estimate_max_minutes IS NULL OR estimate_max_minutes >= estimate_min_minutes
    ),
    price_cents BIGINT NOT NULL CHECK (price_cents >= 0),
    UNIQUE (quote_id, position)
);

INSERT INTO quote_sections (
    id, quote_id, position, title, description,
    estimate_min_minutes, estimate_max_minutes, price_cents
)
SELECT
    id, quote_id, position, title, description,
    estimate_min_minutes, estimate_max_minutes, price_cents
FROM quote_sections_previous;

DROP TABLE quote_sections_previous;
CREATE INDEX quote_sections_quote_position ON quote_sections(quote_id, position);
