# Rust database

A small SQL database for questions about many rows. It runs in the terminal and keeps everything in one folder.

```
$ rust-database data/shop
> SELECT l_shipmode, count(*) AS rows, avg(l_extendedprice) AS average_price
  FROM lineitem WHERE l_shipdate >= '1998-01-01'
  GROUP BY l_shipmode ORDER BY rows DESC;
 l_shipmode   rows  average_price
----------------------------------
 MAIL        98602   38197.884444
 SHIP        98430   38236.580151
 AIR         98361   38314.509720
 FOB         98250   38080.279251
 RAIL        98171   38309.401385
 TRUCK       97606   38251.931684
 REG AIR     97422   38055.240105
7 rows, 36 ms
```

That table has 6 million rows.

## Install

You need [Rust](https://rustup.rs). Then:

```sh
cargo install --git https://github.com/hnrad98/rust-database
```

It's tested on macOS with an Apple processor, and on Linux.

## Try it

`rust-database shop` opens the folder `shop`, and makes it if it isn't there.

```sql
CREATE TABLE sales (id INT, item TEXT, price DECIMAL(10,2), sold DATE);
INSERT INTO sales VALUES (1, 'apple', 2.50, '2026-12-01'), (2, 'pear', 1.20, '2026-12-01');
SELECT item, count(*), sum(price) FROM sales GROUP BY item ORDER BY 3 DESC;
```

`COPY sales FROM 'sales.csv' (HEADER);` loads a CSV file. `help` shows more examples, `tables` lists the tables, and `quit` leaves. SQL can also come from a file: `rust-database shop < questions.sql`.

For something bigger, clone this repository and make the 6 million rows from the top of the page. The file is 766 MB and takes a few seconds. `uvx` comes with [uv](https://docs.astral.sh/uv/).

```sh
uvx tpchgen-cli csv -s 1 --tables=lineitem --output-dir=data
rust-database data/shop < bench/lineitem.sql
rust-database data/shop
```

## In a browser

The folder `web` has a page that runs the same database in your browser, with 600,572 made-up sales to ask about. Besides Rust and uv it needs [Node](https://nodejs.org).

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131
cd web
npm install
npm run sales
npm run engine
npm run build
npm run preview
```

## What it knows

- `CREATE TABLE`, `INSERT` and `COPY ... FROM` a CSV file
- `UPDATE` and `DELETE`, with `WHERE`
- `SELECT` from one table, with `WHERE`, `GROUP BY`, `ORDER BY` and `LIMIT`
- `count`, `sum`, `avg`, `min`, `max`, and calculating with `+`, `-` and `*`
- whole numbers, exact decimals, dates, text and `NULL`

There are no joins, no `HAVING`, no subqueries and no transactions over several statements. If a statement has something in it that the database doesn't know, you get an error and not half an answer.

## How it works

Rows from `INSERT` go into a log first. A statement is confirmed once the log is really on disk, and not earlier. When there are 65,536 rows in it, they move to a column file. `COPY` writes column files directly.

A column file keeps each column by itself, in blocks of 65,536 rows. Numbers are packed into as few bytes as the block needs, and the same text is saved only once per block. For numbers and dates, the smallest and largest value of each block are known. So a question reads only the columns it needs, and skips the blocks where nothing can match.

A column file never changes. If you delete one of its rows, the log notes that the row doesn't count any more, and `UPDATE` deletes the old row and adds the new one in a single save. When more than half of a file is deleted, the next change writes the remaining rows to a new file.

The rest is shared out. Every core takes a block, makes a small answer from it, and takes the next one. In the end the small answers are put together, always in the same order, so the number of cores never changes the result.

Everything that's written has a checksum. If a file gets damaged, you're told so.

## How fast it is

Milliseconds for 6,001,215 rows, next to DuckDB 2.0.1 on the same laptop (Apple M1 Pro). Both use all cores.

| Question | This | DuckDB |
|---|---:|---:|
| Eight totals in 4 groups (Q1) | 84 | 27 |
| One sum over 2% of the rows (Q6) | 20 | 4.5 |
| The 10 most expensive rows | 21 | 2.4 |
| The 10 largest of 1.5 million orders | 73 | 21 |
| The 10 most common comments | 388 | 102 |
| Smallest and largest date and price | 0.3 | 2.5 |
| Counting all rows | 0.1 | 0.2 |

DuckDB is faster at the first five, by three to nine times. The last two don't read the table at all, because the log knows how many rows each block has, and its smallest and largest values. Don't compare those two too closely: DuckDB is asked from Python, and at a tenth of a millisecond that counts. The rows and the first two questions are derived from TPC-H, but these aren't TPC-H results.

`uv run bench/compare.py data/shop data/lineitem.csv` repeats this on your own computer. It also checks that both databases give the same answers.

## How it's tested

Next to the usual tests of SQL and its answers, `cargo test`

- kills the program 30 times while it's saving, and checks that every confirmed row is there exactly once
- runs 20,000 simulated power cuts on a pretend disk, which loses or garbles whatever wasn't synced, while rows are added, changed and deleted
- lets the disk fail while the program keeps running, and goes on after that
- flips single bits in saved files, and checks that each one is reported
- asks the same questions with 1, 2 and 8 threads, and expects the same answers

The kill test also has a long version, with 1,000 kills:

```sh
cargo test --release --test kill -- --ignored killed_1000
```
