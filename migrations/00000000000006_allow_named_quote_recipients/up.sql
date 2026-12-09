DROP INDEX quote_sections_quote_position;
DROP INDEX quotes_user_updated;

ALTER TABLE quote_sections RENAME TO quote_sections_previous;
ALTER TABLE quotes RENAME TO quotes_previous;

CREATE TABLE quotes (
    id TEXT PRIMARY KEY NOT NULL DEFAULT (
        lower(
            hex(randomblob(4)) || '-' ||
            hex(randomblob(2)) || '-4' ||
            substr(hex(randomblob(2)), 2) || '-' ||
            substr('89ab', (random() & 3) + 1, 1) ||
            substr(hex(randomblob(2)), 2) || '-' ||
            hex(randomblob(6))
        )
    ) CHECK (
        length(id) = 36 AND
        substr(id, 9, 1) = '-' AND
        substr(id, 14, 1) = '-' AND
        substr(id, 15, 1) = '4' AND
        substr(id, 19, 1) = '-' AND
        lower(substr(id, 20, 1)) IN ('8', '9', 'a', 'b') AND
        substr(id, 24, 1) = '-' AND
        id NOT GLOB '*[^0-9a-fA-F-]*'
    ),
    user_id TEXT REFERENCES users(discord_id) ON DELETE CASCADE,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    description TEXT NOT NULL CHECK (length(trim(description)) > 0),
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL CHECK (updated_at >= created_at),
    is_visible BOOLEAN NOT NULL DEFAULT TRUE,
    recipient_name TEXT CHECK (
        recipient_name IS NULL OR length(trim(recipient_name)) BETWEEN 1 AND 120
    ),
    CHECK (user_id IS NOT NULL OR recipient_name IS NOT NULL),
    CHECK (user_id IS NOT NULL OR NOT is_visible)
);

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

INSERT INTO quotes (id, user_id, title, description, created_at, updated_at, is_visible, recipient_name)
SELECT id, user_id, title, description, created_at, updated_at, is_visible, recipient_name
FROM quotes_previous;

INSERT INTO quote_sections (id, quote_id, position, title, description, estimate_min_minutes, estimate_max_minutes, price_cents)
SELECT id, quote_id, position, title, description, estimate_min_minutes, estimate_max_minutes, price_cents
FROM quote_sections_previous;

DROP TABLE quote_sections_previous;
DROP TABLE quotes_previous;

CREATE INDEX quotes_user_updated ON quotes(user_id, updated_at DESC);
CREATE INDEX quote_sections_quote_position ON quote_sections(quote_id, position);
