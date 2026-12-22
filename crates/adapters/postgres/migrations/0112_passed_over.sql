-- The builds that stood ready, newer than the revision a person last promoted: none of them goes live by itself later,
-- when its promotion is made late. A project nobody has promoted in since this passed over none.
ALTER TABLE aliases ADD COLUMN passed_over text[] NOT NULL DEFAULT '{}';
