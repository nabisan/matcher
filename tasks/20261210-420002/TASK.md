# Bench on EC2

- STATUS: OPEN
- PRIORITY: 70
- TAGS:

Run make bench on EC2 (nice 19) and record ns per call on the design page.
Add a replay of the recorded option books once venue_paper exists.

EC2, 2026-12-10: m7i-flex.xlarge, Xeon 8488C, nice -n 19, load average 5 to
7 on 4 vCPUs. Two runs there, one on an Apple M4, ns per call:

|                             | EC2 run 1 | EC2 run 2 | M4   |
|-----------------------------+-----------+-----------+------|
| book, 0 own orders          | 19.9      | 23.4      | 15.3 |
| trade, 0 own orders         | 29.1      | 26.0      | 18.1 |
| submit + cancel, 0 resting  | 80.2      | 77.7      | 56.6 |
| amend qty, 0 resting        | 29.5      | 28.2      | 21.5 |
| book, 1 own order           | 32.7      | 28.8      | 25.7 |
| trade, 1 own order          | 23.4      | 22.2      | 16.6 |
| submit + cancel, 1 resting  | 95.8      | 78.3      | 49.9 |
| amend qty, 1 resting        | 31.8      | 29.4      | 22.1 |
| book, 16 own orders         | 71.9      | 73.1      | 80.3 |
| trade, 16 own orders        | 23.0      | 22.8      | 18.6 |
| submit + cancel, 16 resting | 109.9     | 106.7     | 65.0 |
| amend qty, 16 resting       | 32.6      | 32.8      | 23.0 |

Still open: the replay of the recorded option books, and these figures on
the design page.
