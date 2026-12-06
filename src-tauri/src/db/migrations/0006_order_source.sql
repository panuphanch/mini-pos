-- Orders now come from one of two Order sources: the weekly Google Sheet, or
-- สมพร's feed. Every order written before this migration came from the Sheet,
-- so the column default backfills them as 'sheet'.
--
--   source              'sheet' | 'somporn'
--   source_open_amount  whether the feed says the delivery fee is still unknown
--                       (Open amount). Written only by สมพร sync; NULL on Sheet
--                       orders, which resolve Open amount from the operator
--                       override and the ส่งเย็น note instead.
ALTER TABLE "order" ADD COLUMN source TEXT NOT NULL DEFAULT 'sheet'
  CHECK (source IN ('sheet', 'somporn'));
ALTER TABLE "order" ADD COLUMN source_open_amount INTEGER;
