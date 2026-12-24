-- Where a click on the channel of a team leads: the chat, or the page that says who is on call.
ALTER TABLE teams ADD COLUMN link text;   -- http or https, and never with a password in it
