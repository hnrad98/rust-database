-- Eight totals in 4 groups (Q1)
SELECT l_returnflag, l_linestatus, sum(l_quantity), sum(l_extendedprice), sum(l_extendedprice * (1 - l_discount)), sum(l_extendedprice * (1 - l_discount) * (1 + l_tax)), avg(l_quantity), avg(l_extendedprice), avg(l_discount), count(*) FROM lineitem WHERE l_shipdate <= DATE '1998-09-02' GROUP BY l_returnflag, l_linestatus ORDER BY l_returnflag, l_linestatus;
-- One sum over 2% of the rows (Q6)
SELECT sum(l_extendedprice * l_discount) FROM lineitem WHERE l_shipdate >= DATE '1994-01-01' AND l_shipdate < DATE '1995-01-01' AND l_discount BETWEEN 0.05 AND 0.07 AND l_quantity < 24;
-- The 10 most expensive rows
SELECT l_orderkey, l_linenumber, l_extendedprice FROM lineitem ORDER BY l_extendedprice DESC, l_orderkey, l_linenumber LIMIT 10;
-- The 10 largest of 1.5 million orders
SELECT l_orderkey, sum(l_quantity) FROM lineitem GROUP BY l_orderkey ORDER BY sum(l_quantity) DESC, l_orderkey LIMIT 10;
-- The 10 most common comments
SELECT l_comment, count(*) FROM lineitem GROUP BY l_comment ORDER BY count(*) DESC, l_comment LIMIT 10;
-- Smallest and largest date and price
SELECT min(l_shipdate), max(l_shipdate), min(l_extendedprice), max(l_extendedprice) FROM lineitem;
-- Counting all rows
SELECT count(*) FROM lineitem;
