librqbit-tracker-comms 9.1.0 from [rqbit](https://github.com/ikatson/rqbit) (Apache License 2.0), with four changes, all marked "ElectroMagnet" in the code:

- UDP trackers at private addresses are refused, judged by where their name really leads.
- It also starts on devices without IPv6.
- It asks each tracker for up to 200 people at a time.
- It remembers how many seeders and leechers the trackers report.
