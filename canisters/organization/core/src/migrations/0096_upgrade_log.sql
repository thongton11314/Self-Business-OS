-- When the canister was upgraded (#477). An upgrade spends tens of billions of
-- cycles at once, so the daily burn on Operations leaves out the days that
-- held one; kept 60 days, like the cycles samples.
CREATE TABLE upgrade_log (
    at_ns INTEGER PRIMARY KEY
) STRICT;
