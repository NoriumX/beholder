export function orders(query) {
  return {
    create: () => query(`
      BEGIN;
      CREATE TABLE lab_orders (
        run_id uuid PRIMARY KEY,
        order_id text NOT NULL CHECK (order_id ~ '^demo-[0-9]{1,8}$'),
        receipt_id uuid UNIQUE NOT NULL,
        accepted_at timestamptz NOT NULL DEFAULT clock_timestamp()
      );
      CREATE TABLE lab_cancellations (run_id uuid PRIMARY KEY);
      COMMIT;
    `),
    cancel: (run) => query("INSERT INTO lab_cancellations VALUES (:'run')", { run }),
    insert: (run, order, receipt) => query(`
      WITH written AS (
        INSERT INTO lab_orders (run_id, order_id, receipt_id)
        SELECT :'run', :'order', :'receipt'
        WHERE NOT EXISTS (SELECT FROM lab_cancellations WHERE run_id = :'run')
        ON CONFLICT (run_id) DO NOTHING RETURNING 1
      ) SELECT count(*) FROM written;
    `, { run, order, receipt }),
    read: (run) => query(`
      SELECT json_build_object(
        'rows', count(*), 'orderId', min(order_id), 'receiptId', min(receipt_id::text),
        'cancelled', EXISTS (SELECT FROM lab_cancellations WHERE run_id = :'run')
      ) FROM lab_orders WHERE run_id = :'run';
    `, { run }),
  };
}
