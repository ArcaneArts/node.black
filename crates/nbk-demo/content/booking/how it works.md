# How the booking service works

People pick half an hour, leave a name and an address, and get a letter with what to bring. That is all.

It runs on the small computer in the boathouse. If the harbor loses power, so do we, and then nobody rows anyway.

## What happens to a booking

1. Somebody picks a slot. It is held for ten minutes.
2. They leave their name. The slot is theirs.
3. We send a letter, and another one the evening before.
4. If the wind is above 5 at seven in the morning, everybody that day gets a third one.

## What it does not do

- Accounts. Nobody wants one more password for half an hour in a boat.
- Money. The rows are free.

The settings are in [settings.toml]({{ref /booking/settings.toml}}) and the hours in [opening hours]({{ref /booking/opening hours.yaml}}). Both are read again every minute.
