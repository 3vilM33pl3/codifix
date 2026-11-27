-- Exact reply parents are recorded only for new, unambiguous deliveries.
-- Historical/action turns deliberately remain NULL rather than inferred.
ALTER TABLE inbox_messages ADD COLUMN reply_to_message_id UUID;
ALTER TABLE inbox_messages ADD CONSTRAINT inbox_message_scope UNIQUE(id,conversation_id,root_id);
ALTER TABLE inbox_messages ADD CONSTRAINT inbox_reply_scope FOREIGN KEY(reply_to_message_id,conversation_id,root_id) REFERENCES inbox_messages(id,conversation_id,root_id);
ALTER TABLE inbox_messages ADD CONSTRAINT inbox_reply_not_self CHECK(reply_to_message_id <> id);
ALTER TABLE inbox_dispatches ADD COLUMN reply_to_message_id UUID;
ALTER TABLE inbox_dispatches ADD CONSTRAINT inbox_dispatch_reply_scope FOREIGN KEY(reply_to_message_id,conversation_id,root_message_id) REFERENCES inbox_messages(id,conversation_id,root_id);
