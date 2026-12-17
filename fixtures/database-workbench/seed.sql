PRAGMA foreign_keys = ON;

BEGIN;

CREATE TABLE customers (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL
);

CREATE TABLE orders (
  id INTEGER PRIMARY KEY,
  customer_id INTEGER NOT NULL REFERENCES customers (id),
  status TEXT NOT NULL CHECK (status IN ('open', 'closed')),
  total_cents INTEGER NOT NULL,
  note TEXT
);

INSERT INTO customers VALUES (1, 'Acme'), (2, 'Northwind');

WITH RECURSIVE number(id) AS (
  VALUES (1)
  UNION ALL
  SELECT id + 1 FROM number WHERE id < 100000
)
INSERT INTO orders (id, customer_id, status, total_cents, note)
SELECT id, 1 + id % 2, CASE WHEN id % 2 = 0 THEN 'open' ELSE 'closed' END, id * 3,
       CASE WHEN id = 1 THEN hex(zeroblob(65536)) END
FROM number;

CREATE INDEX orders_customer ON orders (customer_id);
CREATE VIEW order_totals AS
SELECT customer_id, COUNT(*) AS order_count, SUM(total_cents) AS total_cents
FROM orders
GROUP BY customer_id;

COMMIT;
