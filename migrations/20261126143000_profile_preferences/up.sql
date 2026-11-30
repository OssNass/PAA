ALTER TABLE app_users
    ADD COLUMN preferred_language TEXT NOT NULL DEFAULT 'en'
        CHECK (preferred_language IN ('en', 'ar')),
    ADD COLUMN locale TEXT NOT NULL DEFAULT 'en-US'
        CHECK (length(locale) BETWEEN 2 AND 64);
