-- The discounts Stripe last said a team's subscription has (coupons, often through a promotion code), as a JSON
-- array, so the plan shows what a month really costs after them. Empty for a subscription with none.
ALTER TABLE billing ADD COLUMN discounts text NOT NULL DEFAULT '[]';
