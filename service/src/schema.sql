-- Apply inside a transaction on creation or the first decision in a draft-only store.
CREATE TABLE IF NOT EXISTS project (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    id TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS manifest (
    digest TEXT PRIMARY KEY,
    entries BLOB NOT NULL
) STRICT;

-- Each insert is both the head movement and its immutable request receipt.
-- There is no operation to move a head back to an old checkpoint ID.
CREATE TABLE IF NOT EXISTS draft (
    seq INTEGER PRIMARY KEY,
    checkpoint TEXT UNIQUE NOT NULL,
    proposal TEXT NOT NULL,
    parent TEXT REFERENCES draft(checkpoint),
    manifest TEXT NOT NULL REFERENCES manifest(digest),
    request_id TEXT UNIQUE NOT NULL,
    request_hash TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS proposal_history ON draft(proposal, seq);

CREATE TABLE IF NOT EXISTS api_clock (
    singleton INTEGER PRIMARY KEY REFERENCES project(singleton),
    revision INTEGER NOT NULL CHECK (revision > 0)
) STRICT;

-- A receipt is the original decision. Current assessments are computed separately.
CREATE TABLE IF NOT EXISTS decision (
    revision INTEGER PRIMARY KEY,
    request_id TEXT UNIQUE NOT NULL,
    request_hash TEXT NOT NULL,
    receipt TEXT NOT NULL,
    id TEXT AS (json_extract(receipt, '$.id')) UNIQUE NOT NULL,
    checkpoint TEXT AS (json_extract(receipt, '$.checkpoint')) REFERENCES draft(checkpoint),
    CHECK (revision = json_extract(receipt, '$.revision')),
    CHECK (request_id = json_extract(receipt, '$.request_id'))
) STRICT;
