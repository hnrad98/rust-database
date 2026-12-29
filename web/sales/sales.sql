CREATE TABLE sales (
    sold DATE,
    shipping TEXT,
    quantity INT,
    price DECIMAL(10,2),
    discount DECIMAL(4,2),
    tax DECIMAL(4,2),
    returned TEXT
);
COPY sales FROM 'sales.csv' (HEADER);
