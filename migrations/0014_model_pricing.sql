CREATE TYPE pricing_source AS ENUM ('custom', 'synced');

CREATE TABLE model_pricing (
    model_id text NOT NULL,
    source pricing_source NOT NULL,
    input_per_m double precision NOT NULL CHECK (
        input_per_m >= 0 AND input_per_m <= 10000 AND input_per_m = input_per_m
    ),
    output_per_m double precision NOT NULL CHECK (
        output_per_m >= 0 AND output_per_m <= 10000 AND output_per_m = output_per_m
    ),
    cache_read_per_m double precision NULL CHECK (
        cache_read_per_m IS NULL
        OR (
            cache_read_per_m >= 0
            AND cache_read_per_m <= 10000
            AND cache_read_per_m = cache_read_per_m
        )
    ),
    cache_write_per_m double precision NULL CHECK (
        cache_write_per_m IS NULL
        OR (
            cache_write_per_m >= 0
            AND cache_write_per_m <= 10000
            AND cache_write_per_m = cache_write_per_m
        )
    ),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (model_id, source)
);
