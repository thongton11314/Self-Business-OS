-- sales_by_day_index (#763)
-- Sales totals for a day, week or month read pos_entry by place and the day an
-- amount belongs to (for_day). Without this index each call read every amount
-- the place ever had: with a year of history on staging, the Sales page went
-- over the 5B instruction limit for a query.
CREATE INDEX pos_entry_for_day ON pos_entry (unit_id, for_day);
