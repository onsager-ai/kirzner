ALTER TABLE campaign_channel_items
ADD COLUMN long_post INTEGER NOT NULL DEFAULT 0 CHECK (long_post IN (0, 1));
