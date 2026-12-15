-- Pinned screens (#391, decision 0044). Each person's own short list of app
-- addresses and titles, kept with their preferences. No business data: an
-- address like /bank?tab=inbox and the menu's name for it.
CREATE TABLE user_pin (
    principal   TEXT    NOT NULL,
    position    INTEGER NOT NULL,
    path        TEXT    NOT NULL,
    title       TEXT    NOT NULL,
    PRIMARY KEY (principal, position)
) STRICT;
