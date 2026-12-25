"""Writes tests/known/rules.txt: when many repeating rules fall, according to
python-dateutil, which most calendars are compared with.

    python3 tools/known-rules.py > tests/known/rules.txt

Each line is a start, a rule and the first times after the start. Rules that
dateutil and RFC 5545 read differently are left out:

- weeks without a weekday, where dateutil gives the whole week
- "every Monday" together with "the second Friday"

One more is left out because dateutil is wrong: it puts January 2, 2022 in week
53, and that year had 52 weeks. Python's own calendar settles it.
"""

import random
from datetime import datetime
from itertools import islice
from multiprocessing import Pool

from dateutil.rrule import rrulestr

DAYS = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
MOST = 14

# The examples of RFC 5545, all but the two that end or start in the past.
EXAMPLES = """
FREQ=DAILY;COUNT=10
FREQ=DAILY;UNTIL=19971224T000000
FREQ=DAILY;INTERVAL=2
FREQ=DAILY;INTERVAL=10;COUNT=5
FREQ=YEARLY;UNTIL=20000131T140000;BYMONTH=1;BYDAY=SU,MO,TU,WE,TH,FR,SA
FREQ=WEEKLY;COUNT=10
FREQ=WEEKLY;INTERVAL=2;WKST=SU
FREQ=WEEKLY;UNTIL=19971007T000000;WKST=SU;BYDAY=TU,TH
FREQ=WEEKLY;INTERVAL=2;UNTIL=19971224T000000;WKST=SU;BYDAY=MO,WE,FR
FREQ=WEEKLY;INTERVAL=2;COUNT=8;WKST=SU;BYDAY=TU,TH
FREQ=MONTHLY;COUNT=10;BYDAY=1FR
FREQ=MONTHLY;INTERVAL=2;COUNT=10;BYDAY=1SU,-1SU
FREQ=MONTHLY;COUNT=6;BYDAY=-2MO
FREQ=MONTHLY;BYMONTHDAY=-3
FREQ=MONTHLY;COUNT=10;BYMONTHDAY=2,15
FREQ=MONTHLY;COUNT=10;BYMONTHDAY=1,-1
FREQ=MONTHLY;INTERVAL=18;COUNT=10;BYMONTHDAY=10,11,12,13,14,15
FREQ=MONTHLY;INTERVAL=2;BYDAY=TU
FREQ=YEARLY;COUNT=10;BYMONTH=6,7
FREQ=YEARLY;INTERVAL=2;COUNT=10;BYMONTH=1,2,3
FREQ=YEARLY;INTERVAL=3;COUNT=10;BYYEARDAY=1,100,200
FREQ=YEARLY;BYDAY=20MO
FREQ=YEARLY;BYWEEKNO=20;BYDAY=MO
FREQ=YEARLY;BYMONTH=3;BYDAY=TH
FREQ=YEARLY;BYDAY=TH;BYMONTH=6,7,8
FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13
FREQ=MONTHLY;BYDAY=SA;BYMONTHDAY=7,8,9,10,11,12,13
FREQ=YEARLY;INTERVAL=4;BYMONTH=11;BYDAY=TU;BYMONTHDAY=2,3,4,5,6,7,8
FREQ=MONTHLY;COUNT=3;BYDAY=TU,WE,TH;BYSETPOS=3
FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-2
FREQ=HOURLY;INTERVAL=3;UNTIL=19970902T170000
FREQ=MINUTELY;INTERVAL=15;COUNT=6
FREQ=MINUTELY;INTERVAL=90;COUNT=4
FREQ=DAILY;BYHOUR=9,10,11,12,13,14,15,16;BYMINUTE=0,20,40
FREQ=MINUTELY;INTERVAL=20;BYHOUR=9,10,11,12,13,14,15,16
FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO
FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU
FREQ=MONTHLY;BYMONTHDAY=15,30;COUNT=5
""".split()


def some(r, all, most):
    return sorted(r.sample(all, r.randint(1, most)))


def signed(r, last, most):
    return sorted({r.choice([1, 1, 1, -1]) * r.randint(1, last) for _ in range(r.randint(1, most))})


def rule(r):
    freq = r.choice(["YEARLY"] * 4 + ["MONTHLY"] * 4 + ["WEEKLY"] * 3 + ["DAILY"] * 2 + ["HOURLY", "HOURLY", "MINUTELY", "SECONDLY"])
    parts = [f"FREQ={freq}"]
    add = lambda name, all: parts.append(f"{name}={','.join(map(str, all))}")
    if r.random() < 0.5:
        add("INTERVAL", [r.choice([2, 2, 3, 4, 5, 7, 13])])
    if r.random() < 0.3:
        add("BYMONTH", some(r, range(1, 13), 4))
    in_day = freq in ("HOURLY", "MINUTELY", "SECONDLY")
    if freq in ("YEARLY", "MONTHLY"):
        kind = r.choice(["none", "day", "month day", "both", "year day", "week"])
        if kind == "week" and freq == "YEARLY":
            add("BYWEEKNO", signed(r, 53, 3))
            add("BYDAY", some(r, DAYS, 3))
        elif kind == "year day" and freq == "YEARLY":
            add("BYYEARDAY", signed(r, 366, 4))
        if kind in ("month day", "both"):
            add("BYMONTHDAY", signed(r, 31, 4))
        if kind == "day":
            if r.random() < 0.6:
                last = 5 if freq == "MONTHLY" or any(p.startswith("BYMONTH=") for p in parts) else 53
                add("BYDAY", [f"{n}{r.choice(DAYS)}" for n in signed(r, last, 3)])
            else:
                add("BYDAY", some(r, DAYS, 5))
        if kind == "both":
            add("BYDAY", some(r, DAYS, 4))
        if kind in ("day", "month day", "both") and r.random() < 0.3:
            add("BYSETPOS", signed(r, 4, 2))
    elif r.random() < 0.6:
        add("BYDAY", some(r, DAYS, 4))
    if r.random() < (0.5 if in_day else 0.15):
        add("BYHOUR", some(r, range(24), 3))
    if r.random() < (0.3 if in_day else 0.1):
        add("BYMINUTE", some(r, range(60), 3))
    if r.random() < 0.05:
        add("BYSECOND", some(r, range(60), 2))
    if r.random() < 0.3:
        add("WKST", [r.choice(DAYS)])
    return parts


def show(t):
    return f"{t.year:04}{t:%m%dT%H%M%S}"


def line(job):
    start, text, count = job
    try:
        near = next(iter(rrulestr(text, dtstart=start)), None)
    except ValueError:
        # Nothing can ever fit. The start still counts.
        return f"{show(start)} {text} "
    # The start always counts here, and does not in dateutil if the rule would
    # not have picked it. So a count only means the same if it did.
    if count and near:
        start = near
        text += f";COUNT={count}"
    after = [t for t in islice(rrulestr(text, dtstart=start), MOST + 1) if t > start][:MOST]
    if "BYWEEKNO=" in text and "WKST" not in text and "-" not in text:
        weeks = [int(n) for n in text.split("BYWEEKNO=")[1].split(";")[0].split(",")]
        if any(t.isocalendar().week not in weeks for t in after):
            return None
    return f"{show(start)} {text} {','.join(map(show, after))}"


def examples():
    for text in EXAMPLES:
        # Each from a day the rule picks, as in the RFC.
        endless = ";".join(p for p in text.split(";") if not p.startswith(("COUNT", "UNTIL")))
        yield next(iter(rrulestr(endless, dtstart=datetime(1997, 9, 2, 9)))), text, None


def made_up(r):
    odd = [datetime(2024, 2, 29, 10), datetime(2027, 1, 31, 8, 30), datetime(2026, 12, 31, 23, 59, 59),
           datetime(2099, 12, 31, 12), datetime(2000, 2, 29), datetime(2026, 1, 1)]
    for _ in range(700):
        start = r.choice(odd) if r.random() < 0.3 else datetime(
            r.randint(1970, 2090), r.randint(1, 12), r.randint(1, 28), r.randint(0, 23), r.choice([0, 15, 30, 59]))
        yield start, ";".join(rule(r)), r.randint(1, 12) if r.random() < 0.4 else None


if __name__ == "__main__":
    jobs = [*examples(), *made_up(random.Random(20261224))]
    with Pool(4) as pool:
        print("\n".join(filter(None, pool.imap(line, jobs, chunksize=8))))
