ALTER TYPE review_status ADD VALUE 'cancelled';

ALTER TABLE reviews
    ADD COLUMN cancel_requested_at timestamptz NULL,
    ADD COLUMN cancelled_by uuid NULL REFERENCES users(id) ON DELETE SET NULL;
