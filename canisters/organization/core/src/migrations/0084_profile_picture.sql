-- Profile pictures (#389, decision 0044). A person's picture is a stored image
-- file they uploaded; NULL shows their initials. Only people who can see the
-- person in the directory may open the file.
ALTER TABLE person ADD COLUMN picture_file_id INTEGER REFERENCES file (id);
