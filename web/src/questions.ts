export const questions = [
  {
    name: 'Shipping',
    sql: `SELECT shipping, count(*) AS sales, sum(price) AS total
FROM sales
GROUP BY shipping
ORDER BY total DESC;`,
  },
  {
    name: 'Biggest sales',
    sql: `SELECT sold, shipping, quantity, price
FROM sales
ORDER BY price DESC
LIMIT 10;`,
  },
  {
    name: 'Discounts',
    sql: `SELECT discount, count(*) AS sales, sum(price * discount) AS given_away
FROM sales
GROUP BY discount
ORDER BY discount;`,
  },
  {
    name: 'Christmas 1997',
    sql: `SELECT sold, count(*) AS sales, sum(price) AS total
FROM sales
WHERE sold BETWEEN '1997-12-20' AND '1997-12-26'
GROUP BY sold
ORDER BY sold;`,
  },
  {
    name: 'Returned',
    sql: `SELECT returned, count(*) AS sales, avg(price) AS average_price
FROM sales
GROUP BY returned;`,
  },
]
