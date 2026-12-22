-- Reasoning token limit: NULL = default, 0 = unlimited, N = custom.
ALTER TABLE settings ADD COLUMN reasoning_max_tokens integer NULL
    CHECK (reasoning_max_tokens IS NULL OR reasoning_max_tokens = 0 OR reasoning_max_tokens BETWEEN 1024 AND 200000);
