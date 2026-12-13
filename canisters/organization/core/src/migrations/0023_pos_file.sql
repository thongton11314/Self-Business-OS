-- Point-of-sale file import (#91): the column mapping saved for a location's
-- files, as JSON written by the browser (the canister stores it and checks only
-- its size). Owned by the sales module.
ALTER TABLE pos_connection ADD COLUMN file_mapping TEXT;
