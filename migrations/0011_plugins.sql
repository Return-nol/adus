-- Optional plugins an admin switches on (install status is per-process runtime state, not stored).
CREATE TABLE plugins (
    id         text PRIMARY KEY,
    enabled    boolean NOT NULL DEFAULT false,
    updated_at timestamptz NOT NULL DEFAULT now()
);

INSERT INTO plugins (id) VALUES ('codegraph');
