-- The first order record creates these tables. Without them, orders are unknown.
-- library_order changes only after recovery, which renews generation, and in a correction,
-- which leaves the previous values in library_request. Events are append-only.
CREATE TABLE IF NOT EXISTS library_order (
    id TEXT PRIMARY KEY,
    source TEXT NOT NULL,
    holder TEXT NOT NULL,
    job TEXT NOT NULL,
    item TEXT NOT NULL,
    location TEXT NOT NULL,
    unit TEXT NOT NULL,
    ordered INTEGER NOT NULL,
    quantity INTEGER NOT NULL CHECK (quantity BETWEEN 1 AND ordered),
    generation INTEGER NOT NULL,
    reason TEXT NOT NULL,
    recorded_at INTEGER NOT NULL,
    UNIQUE (source, holder, job)
) STRICT;
CREATE INDEX IF NOT EXISTS library_order_holder ON library_order(holder);
CREATE INDEX IF NOT EXISTS library_order_lot ON library_order(item, location);

-- The latest row for a source counts. Only a reported delivery can get a second row.
CREATE TABLE IF NOT EXISTS library_order_event (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL REFERENCES library_order(id),
    source TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('reported', 'confirmed', 'rejected', 'cancelled')),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    -- Units of the whole supplier line in this parcel or refund.
    total INTEGER NOT NULL CHECK (total >= quantity),
    at INTEGER NOT NULL,
    reason TEXT NOT NULL,
    recorded_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS library_order_source ON library_order_event(id, source, seq);
