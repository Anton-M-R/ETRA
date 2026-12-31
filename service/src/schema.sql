BEGIN IMMEDIATE;

CREATE TABLE project (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    id TEXT NOT NULL
) STRICT;

CREATE TABLE manifest (
    digest TEXT PRIMARY KEY,
    entries BLOB NOT NULL
) STRICT;

-- Each insert is both the head movement and its immutable request receipt.
-- There is no operation to move a head back to an old checkpoint ID.
CREATE TABLE draft (
    seq INTEGER PRIMARY KEY,
    checkpoint TEXT UNIQUE NOT NULL,
    proposal TEXT NOT NULL,
    parent TEXT REFERENCES draft(checkpoint),
    manifest TEXT NOT NULL REFERENCES manifest(digest),
    request_id TEXT UNIQUE NOT NULL,
    request_hash TEXT NOT NULL
) STRICT;
CREATE INDEX proposal_history ON draft(proposal, seq);
COMMIT;
