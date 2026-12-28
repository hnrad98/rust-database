# /// script
# dependencies = ["duckdb"]
# ///
"""Asks this database and DuckDB the questions in questions.sql, and checks that the answers match.

uv run bench/compare.py data/shop data/lineitem.csv

Both use all cores. Every question runs 9 times, and the time in the middle counts.
"""

import re
import statistics
import subprocess
import sys
import time
from pathlib import Path

import duckdb

RUNS = 9
FOLDER, CSV = sys.argv[1:]
NUMBERS = ["l_quantity", "l_extendedprice", "l_discount", "l_tax"]


def questions():
    lines = Path(__file__).with_name("questions.sql").read_text().splitlines()
    return [(name.removeprefix("-- "), sql) for name, sql in zip(lines[::2], lines[1::2])]


def ask_ours(sql):
    done = subprocess.run(
        ["rust-database", FOLDER],
        input=f"{sql}\n" * RUNS,
        capture_output=True,
        text=True,
        check=True,
    )
    if done.stderr:
        sys.exit(done.stderr)
    ends = re.findall(r"^(\d+) rows?, ([\d.]+) ms$", done.stdout, re.MULTILINE)
    count = int(ends[0][0])
    rows = done.stdout.splitlines()[2 : 2 + count]
    times = [float(ms) for _, ms in ends]
    return [re.split(r"\s{2,}", row.strip()) for row in rows], statistics.median(times)


def ask_duckdb(duck, sql):
    times = []
    for _ in range(RUNS):
        start = time.perf_counter()
        rows = duck.execute(sql).fetchall()
        times.append((time.perf_counter() - start) * 1000)
    return rows, statistics.median(times)


def same(ours, theirs):
    if isinstance(theirs, float):  # an average, which we round
        decimals = len(ours.partition(".")[2])
        return abs(float(ours) - theirs) < 0.51 * 10**-decimals
    return ours == str(theirs).strip()


def main():
    duck = duckdb.connect()
    types = {name: "DECIMAL(15,2)" for name in NUMBERS}
    duck.execute("CREATE TABLE lineitem AS SELECT * FROM read_csv(?, types = ?)", [CSV, types])
    print(f"{'milliseconds':40}{'ours':>8}{'DuckDB ' + duckdb.__version__:>16}")
    for name, sql in questions():
        ours, our_time = ask_ours(sql)
        theirs, their_time = ask_duckdb(duck, sql)
        print(f"{name:40}{our_time:8.1f}{their_time:16.1f}")
        if len(ours) != len(theirs) or not all(all(map(same, *rows)) for rows in zip(ours, theirs)):
            sys.exit(f"The answers are different:\n{ours}\n{theirs}")


main()
