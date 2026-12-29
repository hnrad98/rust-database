# /// script
# requires-python = ">=3.12"
# dependencies = ["duckdb", "tpchgen-cli"]
# ///
"""Makes the sales for the page: 600,572 rows from TPC-H's generator, with plainer names."""

import gzip
import shutil
import subprocess
import tempfile
from pathlib import Path

import duckdb

WEB = Path(__file__).parent.parent
SHIPPING = {
    "AIR": "Air",
    "FOB": "Pickup",
    "MAIL": "Post",
    "RAIL": "Rail",
    "REG AIR": "Express",
    "SHIP": "Ship",
    "TRUCK": "Truck",
}


def make_csv(folder):
    generate = ["tpchgen-cli", "csv", "-s", "0.1", "--tables=lineitem", f"--output-dir={folder}"]
    subprocess.run(generate, check=True)
    names = " ".join(f"WHEN '{old}' THEN '{new}'" for old, new in SHIPPING.items())
    duckdb.execute(f"""
        COPY (
            SELECT l_shipdate AS sold,
                CASE l_shipmode {names} END AS shipping,
                CAST(l_quantity AS INT) AS quantity,
                l_extendedprice AS price,
                l_discount AS discount,
                l_tax AS tax,
                CASE l_returnflag WHEN 'R' THEN 'yes' ELSE 'no' END AS returned
            FROM read_csv('{folder}/lineitem.csv')
            ORDER BY l_shipdate, l_orderkey, l_linenumber
        ) TO '{folder}/sales.csv' (HEADER)
    """)


def load(folder):
    sql = (WEB / "sales/sales.sql").read_text().replace("sales.csv", f"{folder}/sales.csv")
    program = ["cargo", "run", "--release", "--quiet", "--", f"{folder}/shop"]
    subprocess.run(program, cwd=WEB.parent, input=sql, text=True, check=True)


def main():
    made = WEB / "public/sales"
    made.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        make_csv(folder)
        load(folder)
        shutil.copy(f"{folder}/shop/changes.log", made)
        columns = Path(f"{folder}/shop/1.columns").read_bytes()
    # Not called .gz, because some servers unpack those by themselves.
    (made / "1.columns.gzip").write_bytes(gzip.compress(columns, mtime=0))


main()
