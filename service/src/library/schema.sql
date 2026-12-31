-- Rows are append-only, except library_action and library_stock, whose changes
-- also leave a receipt in library_request. Views are computed from these rows.
CREATE TABLE IF NOT EXISTS library_meta (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    version INTEGER NOT NULL,
    location TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS library_request (
    request_id TEXT PRIMARY KEY,
    request_hash TEXT NOT NULL,
    op TEXT NOT NULL,
    reason TEXT NOT NULL,
    recorded_at INTEGER NOT NULL,
    receipt TEXT NOT NULL
) STRICT;

-- record is the exact text that a package carries. entry and project repeat it for lookup.
CREATE TABLE IF NOT EXISTS library_revision (
    seq INTEGER PRIMARY KEY,
    revision TEXT UNIQUE NOT NULL,
    entry TEXT NOT NULL,
    project TEXT NOT NULL,
    number INTEGER NOT NULL,
    record TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS library_entry ON library_revision(entry, number, seq);

-- A correction can arrive without the revision that makes it.
CREATE TABLE IF NOT EXISTS library_correction (
    seq INTEGER PRIMARY KEY,
    revision TEXT UNIQUE NOT NULL,
    entry TEXT NOT NULL,
    record TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS library_adoption (
    seq INTEGER PRIMARY KEY,
    entry TEXT NOT NULL,
    revision TEXT REFERENCES library_revision(revision),
    reason TEXT NOT NULL,
    recorded_at INTEGER NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS library_binding (
    seq INTEGER PRIMARY KEY,
    binding TEXT UNIQUE NOT NULL,
    subject TEXT NOT NULL,
    record TEXT NOT NULL,
    reason TEXT NOT NULL,
    recorded_at INTEGER NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS library_disposition (
    seq INTEGER PRIMARY KEY,
    correction TEXT NOT NULL REFERENCES library_correction(revision),
    subject TEXT NOT NULL,
    action TEXT NOT NULL,
    premises TEXT NOT NULL,
    grounds TEXT NOT NULL,
    reason TEXT NOT NULL,
    recorded_at INTEGER NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS library_disposed ON library_disposition(correction, subject, seq);

-- An allowance works only in the store where the owner made it. A refusal works in each copy.
-- The recovery module appends refusals and leaves out store.
CREATE TABLE IF NOT EXISTS library_grant (
    seq INTEGER PRIMARY KEY,
    destination TEXT NOT NULL,
    entry TEXT NOT NULL,
    access TEXT NOT NULL,
    allow INTEGER NOT NULL,
    onward INTEGER NOT NULL,
    store TEXT NOT NULL DEFAULT '',
    reason TEXT NOT NULL,
    recorded_at INTEGER NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS library_export (
    seq INTEGER PRIMARY KEY,
    package TEXT NOT NULL,
    destination TEXT NOT NULL,
    entry TEXT NOT NULL,
    revision TEXT NOT NULL,
    corrections TEXT NOT NULL,
    recorded_at INTEGER NOT NULL
) STRICT;

-- Until this row exists, the receiver might not have the package.
CREATE TABLE IF NOT EXISTS library_acknowledged (
    package TEXT PRIMARY KEY,
    recorded_at INTEGER NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS library_import (
    seq INTEGER PRIMARY KEY,
    source TEXT NOT NULL,
    entry TEXT NOT NULL,
    onward INTEGER NOT NULL,
    policy INTEGER NOT NULL,
    exported_at INTEGER NOT NULL,
    received_at INTEGER NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS library_object (
    sha256 TEXT PRIMARY KEY,
    bytes BLOB NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS library_stock (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    generation INTEGER NOT NULL,
    location TEXT NOT NULL,
    recovered_at INTEGER NOT NULL,
    reconciled INTEGER NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS library_lot (
    lot TEXT PRIMARY KEY,
    item TEXT NOT NULL,
    location TEXT NOT NULL,
    unit TEXT NOT NULL,
    UNIQUE (item, location)
) STRICT;

CREATE TABLE IF NOT EXISTS library_count (
    seq INTEGER PRIMARY KEY,
    lot TEXT NOT NULL REFERENCES library_lot(lot),
    usable INTEGER NOT NULL CHECK (usable >= 0),
    observed_at INTEGER NOT NULL,
    generation INTEGER NOT NULL,
    reason TEXT NOT NULL,
    recorded_at INTEGER NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS library_action (
    action TEXT PRIMARY KEY,
    version INTEGER NOT NULL,
    holder TEXT NOT NULL,
    purpose TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('held', 'uncertain', 'released', 'consumed')),
    reserved_at INTEGER NOT NULL,
    recorded_at INTEGER NOT NULL,
    consumed_at INTEGER
) STRICT;

CREATE TABLE IF NOT EXISTS library_hold (
    action TEXT NOT NULL REFERENCES library_action(action),
    lot TEXT NOT NULL REFERENCES library_lot(lot),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    used INTEGER NOT NULL DEFAULT 0 CHECK (used BETWEEN 0 AND quantity),
    PRIMARY KEY (action, lot)
) STRICT;

-- Historic receipts in the project that asked for the stock.
CREATE TABLE IF NOT EXISTS library_stock_receipt (
    authority TEXT NOT NULL,
    action TEXT NOT NULL,
    generation INTEGER NOT NULL,
    version INTEGER NOT NULL,
    receipt TEXT NOT NULL,
    PRIMARY KEY (authority, action, generation, version)
) STRICT;
