import { randomUUID } from "node:crypto";
import { expect, it, vi } from "vitest";
import { delivery, redisQueue } from "./delivery.mjs";

it.for([false, true])("redelivers the exact queued order after cancellation=%s without writing twice", async (cancelled) => {
  const run = randomUUID();
  const commit = vi.fn();
  const order = { orderId: "demo-42", receiptId: randomUUID(), commit };
  const orders = { cancel: vi.fn(), insert: vi.fn().mockResolvedValueOnce(Number(!cancelled)).mockResolvedValue(0) };
  const queue = {
    enqueue: vi.fn(), head: () => queue.enqueue.mock.lastCall[1], acknowledge: vi.fn(),
  };
  const controller = new AbortController();
  if (cancelled) controller.abort();
  await delivery(orders, queue, 0, 5).deliver(controller.signal, run, order);
  expect(commit).toHaveBeenCalledTimes(Number(!cancelled));
  expect(orders.cancel).toHaveBeenCalledTimes(Number(cancelled));
  await vi.waitFor(() => expect(queue.acknowledge).toHaveBeenCalledTimes(2));
  expect(queue.enqueue.mock.calls[1]).toEqual(queue.enqueue.mock.calls[0]);
  expect(orders.insert).toHaveBeenLastCalledWith(run, order.orderId, order.receiptId);
  expect(queue.acknowledge.mock.lastCall.slice(2)).toEqual([0, expect.any(Number)]);
});

it("leaves crossed work unacknowledged and refuses to claim a committed order", async () => {
  const orders = { insert: vi.fn() };
  const queue = { enqueue: vi.fn(), head: () => "different", acknowledge: vi.fn() };
  const send = delivery(orders, queue, 0).deliver(new AbortController().signal, randomUUID(), { commit: vi.fn() });
  await expect(send).rejects.toThrow("queue head");
  expect(orders.insert).not.toHaveBeenCalled();
  expect(queue.acknowledge).not.toHaveBeenCalled();
});

it("keeps absent retry evidence distinct from zero new rows", async () => {
  const command = vi.fn().mockResolvedValueOnce([0, null, null, null, null]).mockResolvedValueOnce([0, "2", "2", "0", "3600"]);
  const queue = redisQueue(command);
  const run = randomUUID();
  expect(await queue.read(run)).toMatchObject({ enqueued: 0, retryWrites: null, retryAfterMs: null });
  expect(await queue.read(run)).toEqual({ pending: 0, enqueued: 2, acknowledged: 2, retryWrites: 0, retryAfterMs: 3600 });
});
