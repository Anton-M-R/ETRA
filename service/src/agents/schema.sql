-- Added by the first delegation. Assignment, attempt and effect states stay separate:
-- an attempt can end while a cost it dispatched remains unsettled.
CREATE TABLE IF NOT EXISTS agent_delegation (
    seq INTEGER PRIMARY KEY,
    id TEXT UNIQUE NOT NULL,
    state TEXT NOT NULL DEFAULT 'active'
        CHECK (state IN ('active', 'revoked', 'expired', 'completed', 'stopped')),
    reason TEXT,
    authority INTEGER NOT NULL,
    expires INTEGER NOT NULL,
    body TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS agent_assignment (
    seq INTEGER PRIMARY KEY,
    id TEXT UNIQUE NOT NULL,
    delegation TEXT NOT NULL REFERENCES agent_delegation(id),
    state TEXT NOT NULL CHECK (state IN ('proposed', 'ready', 'claimed', 'parked', 'submitted',
                                         'accepted', 'rejected', 'failed', 'closed')),
    reason TEXT,
    claim TEXT NOT NULL,
    parked_revision INTEGER,
    reopen TEXT,
    body TEXT NOT NULL
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS agent_open_claim ON agent_assignment(claim)
    WHERE state IN ('proposed', 'ready', 'claimed', 'parked', 'submitted');

CREATE TABLE IF NOT EXISTS agent_attempt (
    seq INTEGER PRIMARY KEY,
    id TEXT UNIQUE NOT NULL,
    assignment TEXT NOT NULL REFERENCES agent_assignment(id),
    delegation TEXT NOT NULL REFERENCES agent_delegation(id),
    grant_hash TEXT UNIQUE NOT NULL,
    state TEXT NOT NULL DEFAULT 'live'
        CHECK (state IN ('live', 'finished', 'ended', 'expired', 'revoked')),
    reason TEXT,
    generation INTEGER NOT NULL,
    lease_expires INTEGER NOT NULL,
    basis_revision INTEGER NOT NULL,
    provider TEXT NOT NULL,
    requested_model TEXT NOT NULL,
    reported_model TEXT,
    model_status TEXT NOT NULL DEFAULT 'unconfirmed'
        CHECK (model_status IN ('unconfirmed', 'self_reported', 'confirmed', 'mismatch')),
    process TEXT NOT NULL DEFAULT 'unknown',
    handle TEXT,
    note TEXT,
    started INTEGER NOT NULL,
    body TEXT NOT NULL
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS agent_live_attempt ON agent_attempt(assignment)
    WHERE state = 'live';

CREATE TABLE IF NOT EXISTS agent_effect (
    seq INTEGER PRIMARY KEY,
    id TEXT UNIQUE NOT NULL,
    attempt TEXT NOT NULL REFERENCES agent_attempt(id),
    delegation TEXT NOT NULL REFERENCES agent_delegation(id),
    state TEXT NOT NULL DEFAULT 'reserved'
        CHECK (state IN ('reserved', 'dispatching', 'unknown', 'settled', 'not_sent')),
    maximum INTEGER NOT NULL CHECK (maximum > 0),
    actual INTEGER CHECK (actual >= 0),
    provider_reference TEXT,
    evidence TEXT,
    body TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS agent_result (
    seq INTEGER PRIMARY KEY,
    id TEXT UNIQUE NOT NULL,
    attempt TEXT NOT NULL REFERENCES agent_attempt(id),
    assignment TEXT NOT NULL REFERENCES agent_assignment(id),
    late TEXT,
    basis_revision INTEGER NOT NULL,
    received INTEGER NOT NULL,
    body TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS agent_request (
    id TEXT PRIMARY KEY,
    hash TEXT NOT NULL,
    response TEXT NOT NULL
) STRICT;
