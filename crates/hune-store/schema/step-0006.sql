-- Step 6 of the Hune schema: the destination of a message. A pair and an outbox row hold the destination
-- that the alert chose, as a Discord channel id or a Telegram chat id. The empty text means "no destination":
-- the pair of a fixed channel. The key of a pair gets the destination. The table of the choice of a Discord
-- channel is dropped: no code reads it, because the destination is in the alert.
ALTER TABLE public.hune_alert_incident_channels ADD COLUMN dest text NOT NULL DEFAULT '';
ALTER TABLE public.hune_alert_incident_channels ADD COLUMN dest_label text;
ALTER TABLE public.hune_alert_outbox ADD COLUMN dest text NOT NULL DEFAULT '';

ALTER TABLE public.hune_alert_outbox DROP CONSTRAINT hune_alert_outbox_incident_id_channel_fkey;
ALTER TABLE public.hune_alert_outbox DROP CONSTRAINT hune_alert_outbox_incident_id_channel_seq_key;
ALTER TABLE public.hune_alert_incident_channels DROP CONSTRAINT hune_alert_incident_channels_pkey;

ALTER TABLE public.hune_alert_incident_channels
    ADD CONSTRAINT hune_alert_incident_channels_pkey PRIMARY KEY (incident_id, channel, dest);
ALTER TABLE public.hune_alert_incident_channels
    ADD CONSTRAINT hune_alert_incident_channels_dest_check CHECK (dest ~ '^(-?[0-9]{1,20})?$');
ALTER TABLE public.hune_alert_incident_channels
    ADD CONSTRAINT hune_alert_incident_channels_dest_label_check
    CHECK (dest_label IS NULL OR (dest <> '' AND char_length(dest_label) BETWEEN 1 AND 100));
ALTER TABLE public.hune_alert_outbox
    ADD CONSTRAINT hune_alert_outbox_dest_check CHECK (dest ~ '^(-?[0-9]{1,20})?$');
ALTER TABLE public.hune_alert_outbox
    ADD CONSTRAINT hune_alert_outbox_incident_id_channel_dest_seq_key UNIQUE (incident_id, channel, dest, seq);
ALTER TABLE public.hune_alert_outbox
    ADD CONSTRAINT hune_alert_outbox_incident_id_channel_dest_fkey FOREIGN KEY (incident_id, channel, dest)
    REFERENCES public.hune_alert_incident_channels (incident_id, channel, dest) ON DELETE RESTRICT;

DROP TABLE public.hune_alert_channel_targets;
