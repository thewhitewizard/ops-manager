-- The database of the demo bookshop, owned by its own user.

create table authors (
    id integer generated always as identity primary key,
    name text not null,
    born date,
    country char(2)
);

create table books (
    id integer generated always as identity primary key,
    author_id integer not null references authors,
    title text not null,
    isbn text unique,
    price numeric(8, 2) not null check (price >= 0),
    stock integer not null default 0,
    published date,
    tags text[] not null default '{}'
);
create index books_author on books (author_id);

create table customers (
    id integer generated always as identity primary key,
    email text not null unique,
    name text not null,
    created_at timestamptz not null default now()
);

create table orders (
    id bigint generated always as identity primary key,
    customer_id integer not null references customers,
    status text not null default 'pending'
        check (status in ('pending', 'paid', 'shipped', 'cancelled')),
    created_at timestamptz not null default now(),
    details jsonb
);
create index orders_customer on orders (customer_id, created_at desc);

create table order_items (
    order_id bigint not null references orders on delete cascade,
    book_id integer not null references books,
    quantity integer not null check (quantity > 0),
    price numeric(8, 2) not null,
    primary key (order_id, book_id)
);

create sequence invoice_number start with 1000;

insert into authors (name, born, country) values
    ('Ada Lovelace', '1815-12-10', 'GB'),
    ('Alan Turing', '1912-06-23', 'GB'),
    ('Grace Hopper', '1906-12-09', 'US'),
    ('Edsger Dijkstra', '1930-05-11', 'NL'),
    ('Barbara Liskov', '1939-11-07', 'US'),
    ('Donald Knuth', '1938-01-10', 'US'),
    ('Margaret Hamilton', '1936-08-17', 'US'),
    ('Niklaus Wirth', '1934-02-15', 'CH');

insert into books (author_id, title, isbn, price, stock, published, tags)
select 1 + (n % 8),
       'Volume ' || n || ' of the collected notes',
       '978-' || lpad(n::text, 9, '0'),
       round((5 + (n * 7 % 60))::numeric + 0.99, 2),
       n * 13 % 40,
       date '1990-01-01' + n * 37,
       case when n % 3 = 0 then '{classic}' else '{}' end::text[]
from generate_series(1, 240) as n;

insert into customers (email, name, created_at)
select 'reader' || n || '@example.com', 'Reader ' || n, now() - n * interval '3 hours'
from generate_series(1, 2000) as n;

insert into orders (customer_id, status, created_at, details)
select 1 + (n % 2000),
       (array['pending', 'paid', 'shipped', 'cancelled'])[1 + n % 4],
       now() - n * interval '7 minutes',
       case when n % 5 = 0 then jsonb_build_object('gift', true, 'note', 'Happy reading') end
from generate_series(1, 25000) as n;

insert into order_items (order_id, book_id, quantity, price)
select o.id, 1 + (o.id * 31 % 240), 1 + o.id % 3, 12.99
from orders o;

create view best_sellers as
select b.id, b.title, a.name as author, sum(i.quantity) as sold
from books b
join authors a on a.id = b.author_id
join order_items i on i.book_id = b.id
group by b.id, a.name
order by sold desc;

create materialized view monthly_sales as
select date_trunc('month', o.created_at) as month, count(*) as orders,
       sum(i.quantity * i.price) as revenue
from orders o join order_items i on i.order_id = o.id
where o.status <> 'cancelled'
group by 1;

create function order_total(target bigint) returns numeric
language sql stable as $$
    select coalesce(sum(quantity * price), 0) from order_items where order_id = target
$$;

create procedure restock(book integer, amount integer)
language plpgsql as $$
begin
    update books set stock = stock + amount where id = book;
    raise notice 'Book % has % more copies', book, amount;
end
$$;

create schema audit;

create table audit.events (
    id bigint generated always as identity primary key,
    at timestamptz not null default now(),
    actor text not null,
    action text not null
);

insert into audit.events (actor, action)
values ('deploy', 'migration 42 applied'), ('admin', 'price update');

analyze authors, books, customers, orders, order_items, audit.events;
