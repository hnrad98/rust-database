CREATE TABLE lineitem (
  l_orderkey INT, l_partkey INT, l_suppkey INT, l_linenumber INT,
  l_quantity DECIMAL(15,2), l_extendedprice DECIMAL(15,2),
  l_discount DECIMAL(15,2), l_tax DECIMAL(15,2),
  l_returnflag TEXT, l_linestatus TEXT,
  l_shipdate DATE, l_commitdate DATE, l_receiptdate DATE,
  l_shipinstruct TEXT, l_shipmode TEXT, l_comment TEXT);

COPY lineitem FROM 'data/lineitem.csv' (HEADER);
