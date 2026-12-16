-- Onboarding documents signed on the phone (#588, decision 0075, board 95):
-- policies and the offer letter to read and sign, and uploads (photo ID, work
-- permit) for HR to review. Nothing is deleted: a new version keeps every
-- older signature.

-- A document a company asks people to sign or upload.
CREATE TABLE hr_doc (
    id             INTEGER PRIMARY KEY,
    company_id     INTEGER NOT NULL REFERENCES node (id),
    name           TEXT    NOT NULL,
    -- sign: read and sign; offer: the offer letter, filled from the approved
    -- hire; upload: a photo or PDF for HR to review.
    kind           TEXT    NOT NULL CHECK (kind IN ('sign', 'offer', 'upload')),
    archived       INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    updated_by     TEXT    NOT NULL,
    updated_at_ns  INTEGER NOT NULL,
    UNIQUE (company_id, name)
) STRICT;

-- The job titles a document is for. None: every title at the company.
CREATE TABLE hr_doc_title (
    doc_id        INTEGER NOT NULL REFERENCES hr_doc (id),
    job_title_id  INTEGER NOT NULL REFERENCES job_title (id),
    PRIMARY KEY (doc_id, job_title_id)
) STRICT, WITHOUT ROWID;

-- Each published text, never changed once saved.
CREATE TABLE hr_doc_version (
    id               INTEGER PRIMARY KEY,
    doc_id           INTEGER NOT NULL REFERENCES hr_doc (id),
    version          INTEGER NOT NULL CHECK (version >= 1),
    body             TEXT    NOT NULL,
    -- Lowercase hex SHA-256 of the body.
    sha256           TEXT    NOT NULL CHECK (length(sha256) = 64),
    published_by     TEXT    NOT NULL,
    published_at_ns  INTEGER NOT NULL,
    UNIQUE (doc_id, version)
) STRICT;

CREATE TABLE hr_doc_signature (
    id            INTEGER PRIMARY KEY,
    person_id     INTEGER NOT NULL REFERENCES person (id),
    version_id    INTEGER NOT NULL REFERENCES hr_doc_version (id),
    typed_name    TEXT    NOT NULL,
    -- The offer letter as filled for this person; NULL for other documents,
    -- whose text is the version's body.
    signed_text   TEXT,
    -- SHA-256 of the text signed.
    sha256        TEXT    NOT NULL CHECK (length(sha256) = 64),
    signed_by     TEXT    NOT NULL,
    signed_at_ns  INTEGER NOT NULL,
    UNIQUE (person_id, version_id)
) STRICT;

CREATE TABLE hr_doc_upload (
    id              INTEGER PRIMARY KEY,
    doc_id          INTEGER NOT NULL REFERENCES hr_doc (id),
    person_id       INTEGER NOT NULL REFERENCES person (id),
    file_id         INTEGER NOT NULL REFERENCES file (id),
    uploaded_by     TEXT    NOT NULL,
    uploaded_at_ns  INTEGER NOT NULL,
    reviewed_by     TEXT,
    reviewed_at_ns  INTEGER
) STRICT;
CREATE INDEX hr_doc_upload_person ON hr_doc_upload (person_id, doc_id);
CREATE INDEX hr_doc_upload_file ON hr_doc_upload (file_id);
