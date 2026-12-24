import { randomUUID } from "node:crypto";
import { expect, it, vi } from "vitest";
import { resumePending } from "./recovery.mjs";

function scenario() {
  const run = randomUUID();
  const row = { orderId: "demo-42", receiptId: randomUUID(), rows: 1, cancelled: false };
  const item = JSON.stringify({ run, orderId: row.orderId, receiptId: row.receiptId });
  const orders = { read: vi.fn().mockResolvedValue(row), insert: vi.fn().mockResolvedValue(0) };
  const queue = { head: vi.fn().mockResolvedValue(item), acknowledge: vi.fn() };
  return { run, row, item, orders, queue };
}

it("recovers the original message and acknowledges only the already committed receipt", async () => {
  const { run, row, item, orders, queue } = scenario();
  expect(await resumePending(orders, queue, run, item)).toBe(0);
  expect(orders.insert).toHaveBeenCalledWith(run, row.orderId, row.receiptId);
  expect(queue.acknowledge).toHaveBeenCalledExactlyOnceWith(run, item, 0, undefined, undefined);
  queue.head.mockResolvedValue(null);
  await expect(resumePending(orders, queue, run, item)).rejects.toThrow("pending delivery");
  expect(queue.acknowledge).toHaveBeenCalledTimes(1);
});

it.for([{ rows: 0 }, { rows: 2 }, { cancelled: true }, { orderId: "other" }, { receiptId: "other" }])(
  "leaves conflicting evidence pending %j", async (change) => {
    const { run, row, item, orders, queue } = scenario();
    orders.read.mockResolvedValue({ ...row, ...change });
    await expect(resumePending(orders, queue, run, item)).rejects.toThrow("Stored order");
    expect(orders.insert).not.toHaveBeenCalled();
    expect(queue.acknowledge).not.toHaveBeenCalled();
  },
);

it("refuses crossed messages, a new write or an order changed during recovery", async () => {
  const { run, row, item, orders, queue } = scenario();
  await expect(resumePending(orders, queue, randomUUID(), item)).rejects.toThrow("another run");
  await expect(resumePending(orders, queue, run, "changed")).rejects.toThrow("pending delivery");
  expect(orders.insert).not.toHaveBeenCalled();
  orders.insert.mockResolvedValueOnce(1);
  await expect(resumePending(orders, queue, run, item)).rejects.toThrow("new order");
  orders.read.mockResolvedValueOnce(row).mockResolvedValueOnce({ ...row, rows: 0 });
  await expect(resumePending(orders, queue, run, item)).rejects.toThrow("Stored order");
  expect(queue.acknowledge).not.toHaveBeenCalled();
});
