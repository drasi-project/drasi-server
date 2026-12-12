-- Copyright 2025 The Drasi Authors.
--
-- Licensed under the Apache License, Version 2.0 (the "License");
-- you may not use this file except in compliance with the License.
-- You may obtain a copy of the License at
--
--     http://www.apache.org/licenses/LICENSE-2.0
--
-- Unless required by applicable law or agreed to in writing, software
-- distributed under the License is distributed on an "AS IS" BASIS,
-- WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
-- See the License for the specific language governing permissions and
-- limitations under the License.

-- Getting Started Tutorial Database Schema
-- This schema mirrors the Drasi Platform getting-started tutorial

-- Suppress all noisy output during setup
\set QUIET on
SET client_min_messages = ERROR;

-- Create user with replication privileges for CDC
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_user WHERE usename = 'drasi_user') THEN
        CREATE USER drasi_user WITH REPLICATION LOGIN PASSWORD 'drasi_password';
    END IF;
END
$$;

-- Grant permissions on the database
GRANT CREATE ON DATABASE getting_started TO drasi_user;
GRANT ALL PRIVILEGES ON DATABASE getting_started TO drasi_user;

-- Drop existing table if exists
DROP TABLE IF EXISTS "Message" CASCADE;

-- Message table matching Platform tutorial schema
-- Stores messages with sender and content
CREATE TABLE "Message" (
    "MessageId" SERIAL PRIMARY KEY,
    "From" VARCHAR(50) NOT NULL,
    "Message" VARCHAR(200) NOT NULL,
    "CreatedAt" TIMESTAMP DEFAULT CURRENT_TIMESTAMP
);

-- Set REPLICA IDENTITY to FULL for complete CDC support
-- This ensures all columns are included in change events
ALTER TABLE "Message" REPLICA IDENTITY FULL;

-- Ensure drasi_user owns the table
ALTER TABLE "Message" OWNER TO drasi_user;

-- Grant permissions to drasi_user
GRANT USAGE ON SCHEMA public TO drasi_user;
GRANT SELECT ON ALL TABLES IN SCHEMA public TO drasi_user;
GRANT ALL PRIVILEGES ON ALL TABLES IN SCHEMA public TO drasi_user;
GRANT ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public TO drasi_user;

-- Create publication for logical replication and ensure Message table is included
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_publication WHERE pubname = 'drasi_pub') THEN
        -- The PostgreSQL source refuses a publication that publishes TRUNCATE.
        CREATE PUBLICATION drasi_pub FOR TABLE "Message" WITH (publish = 'insert, update, delete');
    ELSIF NOT EXISTS (
        SELECT 1 FROM pg_publication_tables
        WHERE pubname = 'drasi_pub' AND tablename = 'Message'
    ) THEN
        ALTER PUBLICATION drasi_pub ADD TABLE "Message";
    END IF;
END
$$;

-- Insert initial sample data (only if table is empty)
-- This must happen BEFORE the replication slot is created so that
-- existing data is loaded via bootstrap, not replayed as change events.
INSERT INTO "Message" ("From", "Message")
SELECT * FROM (VALUES
    ('Buzz Lightyear', 'To infinity and beyond!'),
    ('Brian Kernighan', 'Hello World'),
    ('Antoninus', 'I am Spartacus'),
    ('David', 'I am Spartacus')
) AS data("From", "Message")
WHERE NOT EXISTS (SELECT 1 FROM "Message");

-- Create replication slot for CDC (if not exists)
-- The slot captures only changes made AFTER this point.
-- Existing table data is retrieved via bootstrap when queries start.
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_replication_slots WHERE slot_name = 'drasi_slot') THEN
        PERFORM pg_create_logical_replication_slot('drasi_slot', 'pgoutput');
    END IF;
END
$$;

-- Show the summary
SET client_min_messages = NOTICE;
DO $$
BEGIN
    RAISE NOTICE 'Getting Started database initialized successfully!';
    RAISE NOTICE 'Tables: Message';
    RAISE NOTICE 'Publication: drasi_pub';
    RAISE NOTICE 'Replication slot: drasi_slot';
END
$$;
