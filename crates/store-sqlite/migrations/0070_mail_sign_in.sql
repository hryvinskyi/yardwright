-- When the person of a browser session last proved who they are; 0, long ago, for the sessions there are.
ALTER TABLE ui_sessions ADD COLUMN proved_at INTEGER NOT NULL DEFAULT 0;

-- Whether a link sent to the address signs a browser in as the member; only they allow it, and only for a
-- mail address they confirmed.
ALTER TABLE notify_channels ADD COLUMN signs_in INTEGER NOT NULL DEFAULT 0
    CHECK (signs_in = 0 OR (signs_in = 1 AND state = 'confirmed' AND kind = 'email'));

-- Whom a link sent to an address signs in, whatever the case of its Latin letters.
CREATE INDEX notify_channels_signing_in ON notify_channels (address COLLATE NOCASE) WHERE signs_in = 1;
