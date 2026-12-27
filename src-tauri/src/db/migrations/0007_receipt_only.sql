-- What Print produces for an order, chosen by the operator on the Orders page:
--
--   NULL / 0  บิล: the slip with its PromptPay QR
--   1         ใบเสร็จ: the same slip without the QR, for when the bill was
--             already sent online. It does not mean the order is paid.
--
-- Sync never writes this column, so the choice survives a re-sync.
ALTER TABLE "order" ADD COLUMN receipt_only INTEGER;
