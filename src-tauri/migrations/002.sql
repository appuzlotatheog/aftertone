ALTER TABLE transfers ADD COLUMN bytes_per_second INTEGER;
ALTER TABLE transfers ADD COLUMN observed_ms INTEGER;
PRAGMA user_version=2;
