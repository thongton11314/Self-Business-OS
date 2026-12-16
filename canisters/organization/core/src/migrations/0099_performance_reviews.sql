-- Performance reviews (#536, decision 0069, mockup board 62). A cycle covers a
-- period; each person in it gets one review with a reviewer. Written text (self
-- review, manager notes and goals, the person's reply) is sealed in the browser
-- with vetKeys to three identities: the company's HR key, the person and the
-- reviewer. The canister keeps only ciphertext. Ratings stay readable so team
-- and place averages work.
CREATE TABLE review_area (
    id        INTEGER PRIMARY KEY,
    name      TEXT    NOT NULL,
    position  INTEGER NOT NULL,
    active    INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1))
) STRICT;
INSERT INTO review_area (name, position) VALUES
    ('Reliability', 1), ('Quality of work', 2), ('Teamwork', 3), ('Customer care', 4);

CREATE TABLE review_cycle (
    id            INTEGER PRIMARY KEY,
    name          TEXT    NOT NULL,
    first_day     TEXT    NOT NULL,
    last_day      TEXT    NOT NULL,
    self_due      TEXT    NOT NULL,
    manager_due   TEXT    NOT NULL,
    created_by    TEXT    NOT NULL,
    created_at_ns INTEGER NOT NULL,
    CHECK (last_day >= first_day)
) STRICT;

CREATE TABLE perf_review (
    id                 INTEGER PRIMARY KEY,
    cycle_id           INTEGER NOT NULL REFERENCES review_cycle (id),
    person_id          INTEGER NOT NULL REFERENCES person (id),
    company_id         INTEGER NOT NULL REFERENCES node (id),
    place_id           INTEGER REFERENCES node (id),
    reviewer_id        INTEGER REFERENCES person (id),
    step               TEXT    NOT NULL DEFAULT 'open' CHECK (step IN ('open', 'signed', 'acknowledged')),
    hr_version         INTEGER NOT NULL DEFAULT 1,
    self_hr            BLOB,
    self_person        BLOB,
    self_reviewer      BLOB,
    self_at_ns         INTEGER,
    mgr_hr             BLOB,
    mgr_person         BLOB,
    mgr_reviewer       BLOB,
    mgr_at_ns          INTEGER,
    reply_hr           BLOB,
    reply_person       BLOB,
    reply_reviewer     BLOB,
    signed_at_ns       INTEGER,
    acknowledged_at_ns INTEGER,
    updated_by         TEXT    NOT NULL,
    updated_at_ns      INTEGER NOT NULL,
    UNIQUE (cycle_id, person_id)
) STRICT;
CREATE INDEX perf_review_reviewer ON perf_review (reviewer_id, step);
CREATE INDEX perf_review_person ON perf_review (person_id);

CREATE TABLE perf_rating (
    review_id INTEGER NOT NULL REFERENCES perf_review (id),
    area_id   INTEGER NOT NULL REFERENCES review_area (id),
    rating    INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 5),
    PRIMARY KEY (review_id, area_id)
) STRICT;
